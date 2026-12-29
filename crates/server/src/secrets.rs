//! Secrets at rest: provider keys are sealed with AES-256-GCM under the server's secret key before they reach
//! the database.
//!
//! The secret key comes from `OPENRUSTBOT_SECRET_KEY` (32 bytes, base64) or from `<data>/secret-key` (0600),
//! made on first start. The file is inside the data folder, so a backup carries it; with the variable, the
//! person keeps the key apart from the backups, and a restore needs it again to read the keys.
//!
//! This keeps the keys out of the database file and the backups' plain view; it is no boundary against a bot
//! with full access, which runs as the same user (see the risks in the PRD).

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use anyhow::Context;
use base64::Engine;
use rand::RngCore;
use std::path::Path;

const FILE: &str = "secret-key";
/// The first bytes of every sealed value: the format, so a later one can be told apart.
const VERSION: &[u8] = b"s1";

pub struct Sealer {
    aead: Aes256Gcm,
    /// The key the database file is encrypted with when the person turns that on, derived from the secret key.
    database: [u8; 32],
}

impl Sealer {
    /// The key given, or the key file of the data folder, made when missing.
    pub fn load(data_dir: &Path, given: Option<&str>) -> anyhow::Result<Sealer> {
        match Self::read(data_dir, given)? {
            Some(s) => Ok(s),
            None => {
                // A database already there was written with a key: a new one would leave every value sealed before it
                // unopenable, and mix the two.
                if !matches!(crate::db_seal::stored(data_dir)?, crate::db_seal::Stored::Missing) {
                    anyhow::bail!(
                        "the secret key is missing: {} holds a database, but there is no {FILE} beside it and OPENRUSTBOT_SECRET_KEY is not set; \
                         restore the key the data was written with",
                        data_dir.display()
                    );
                }
                let mut bytes = [0u8; 32];
                rand::rng().fill_bytes(&mut bytes);
                let text = base64::engine::general_purpose::STANDARD.encode(bytes);
                engine::platform::write_private_new(&data_dir.join(FILE), &text)?;
                Self::from_text(&text)
            }
        }
    }

    /// The key given, or the key file of the data folder; none when there is neither. Makes nothing, for the
    /// commands that read a data folder (a backup, a restore) and must not leave a new key in it.
    pub fn read(data_dir: &Path, given: Option<&str>) -> anyhow::Result<Option<Sealer>> {
        if let Some(k) = given {
            return Self::from_text(k).map(Some).context("the secret key in OPENRUSTBOT_SECRET_KEY cannot be used");
        }
        let path = data_dir.join(FILE);
        match std::fs::read_to_string(&path) {
            Ok(t) => Self::from_text(&t).map(Some).with_context(|| {
                format!(
                    "the secret key in {} cannot be used: restore that file from a backup, or delete it if this folder holds no database",
                    path.display()
                )
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(|| format!("read {}", path.display())),
        }
    }

    fn from_text(text: &str) -> anyhow::Result<Sealer> {
        let text = text.trim();
        anyhow::ensure!(!text.chars().all(|c| c == '\0' || c.is_whitespace()), "the secret key is empty or zero-filled");
        let bytes = base64::engine::general_purpose::STANDARD.decode(text).context("the secret key is not base64")?;
        anyhow::ensure!(bytes.len() == 32, "the secret key must be 32 bytes, not {}", bytes.len());
        let aead = Aes256Gcm::new_from_slice(&bytes).map_err(|_| anyhow::anyhow!("the secret key must be 32 bytes"))?;
        // A key of its own, so the database's encryption and the sealed values never share one.
        let mut database = [0u8; 32];
        hkdf::Hkdf::<sha2::Sha256>::new(None, &bytes)
            .expand(b"openrustbot database file", &mut database)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        Ok(Sealer { aead, database })
    }

    /// The key the database file is encrypted with (see `db_seal`).
    pub fn database_key(&self) -> &[u8; 32] {
        &self.database
    }

    /// `plain` sealed under a fresh nonce; `bound` names what it belongs to, and opening checks it.
    pub fn seal(&self, plain: &str, bound: &[u8]) -> Vec<u8> {
        let mut nonce = [0u8; 12];
        rand::rng().fill_bytes(&mut nonce);
        // AES-GCM refuses only a message beyond 2^36 bytes, which no stored value approaches.
        #[expect(clippy::expect_used, reason = "encryption fails only for a message beyond 2^36 bytes")]
        let sealed = self.aead.encrypt(&Nonce::from(nonce), Payload { msg: plain.as_bytes(), aad: bound }).expect("seal");
        [VERSION, &nonce, &sealed].concat()
    }

    /// The plain text, or `None` when the value was sealed under another key, for something else, or changed.
    pub fn open(&self, sealed: &[u8], bound: &[u8]) -> Option<String> {
        let rest = sealed.strip_prefix(VERSION)?;
        if rest.len() < 12 + 16 {
            return None;
        }
        let (nonce, body) = rest.split_at(12);
        let nonce = Nonce::from(<[u8; 12]>::try_from(nonce).ok()?);
        let plain = self.aead.decrypt(&nonce, Payload { msg: body, aad: bound }).ok()?;
        String::from_utf8(plain).ok()
    }
}

/// What a provider key is bound to: its owner and its provider, so a sealed key moved to another row opens
/// nowhere.
pub fn provider_bound(owner: &str, provider: &str) -> Vec<u8> {
    format!("openrustbot provider key\0{owner}\0{provider}").into_bytes()
}

/// A key or token as the person pasted it, without the characters that show as nothing, which a page or a chat it was
/// copied from may add. None when something is left in it that no key has: it goes in a request's header, and one with
/// a space, or a dash or letter an app put in the place of a plain one, would fail there with nothing to say why.
pub fn pasted(given: &str) -> Option<String> {
    let key = engine::unseen::clean(given).trim().to_owned();
    key.chars().all(|c| c.is_ascii_graphic()).then_some(key)
}

/// What an AI account's sealed token or key is bound to: its id, so one moved to another row does not open.
pub fn ai_account_bound(id: &str) -> Vec<u8> {
    format!("openrustbot ai account\0{id}").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pasted_key_loses_what_shows_as_nothing_and_is_refused_with_a_letter_no_key_has() {
        assert_eq!(pasted(" \u{feff}sk-a\u{200b}b_1\n").as_deref(), Some("sk-ab_1"));
        assert_eq!(pasted("").as_deref(), Some(""));
        for odd in ["two words", "sk\u{2013}ab", "sk-\u{430}b", "sk\tab"] {
            assert_eq!(pasted(odd), None, "{odd:?}");
        }
    }

    #[test]
    fn a_zero_filled_or_partial_key_file_is_refused_and_names_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        std::fs::write(&path, [0u8; 44]).unwrap();
        let said = format!("{:#}", Sealer::load(dir.path(), None).err().unwrap());
        assert!(said.contains(&path.display().to_string()), "{said}");
        assert!(said.contains("empty or zero-filled"), "{said}");
        std::fs::write(&path, "not-base64!").unwrap();
        let said = format!("{:#}", Sealer::load(dir.path(), None).err().unwrap());
        assert!(said.contains(&path.display().to_string()) && said.contains("not base64"), "{said}");
        let short = base64::engine::general_purpose::STANDARD.encode([7u8; 16]);
        std::fs::write(&path, &short).unwrap();
        let said = format!("{:#}", Sealer::load(dir.path(), None).err().unwrap());
        assert!(said.contains("32 bytes"), "{said}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), short, "the file is left as it was found");
    }

    #[test]
    fn sealed_values_open_only_where_they_belong() {
        let dir = tempfile::tempdir().unwrap();
        let s = Sealer::load(dir.path(), None).unwrap();
        let meta = std::fs::metadata(dir.path().join(FILE)).unwrap();
        assert!(!cfg!(unix) || engine::platform::mode(&meta) & 0o777 == 0o600);
        let a = s.seal("sk-secret", &provider_bound("p1", "openai"));
        assert!(!a.windows(9).any(|w| w == b"sk-secret"));
        assert_ne!(a, s.seal("sk-secret", &provider_bound("p1", "openai")), "a fresh nonce each time");
        assert_eq!(s.open(&a, &provider_bound("p1", "openai")).as_deref(), Some("sk-secret"));
        assert_eq!(s.open(&a, &provider_bound("p2", "openai")), None);
        assert_eq!(s.open(&a, &provider_bound("p1", "xai")), None);
        let mut changed = a.clone();
        *changed.last_mut().unwrap() ^= 1;
        assert_eq!(s.open(&changed, &provider_bound("p1", "openai")), None);
        // The same file gives the same key; another key opens nothing.
        let again = Sealer::load(dir.path(), None).unwrap();
        assert_eq!(again.open(&a, &provider_bound("p1", "openai")).as_deref(), Some("sk-secret"));
        let other = Sealer::load(dir.path(), Some(&base64::engine::general_purpose::STANDARD.encode([7u8; 32]))).unwrap();
        assert_eq!(other.open(&a, &provider_bound("p1", "openai")), None);
        assert!(Sealer::load(dir.path(), Some("c2hvcnQ=")).is_err());
        // A database with no key beside it is not given a new one.
        std::fs::remove_file(dir.path().join(FILE)).unwrap();
        std::fs::write(dir.path().join(crate::db_seal::DB), b"SQLite format 3\0").unwrap();
        let refused = Sealer::load(dir.path(), None).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(refused.contains("secret key is missing"), "{refused}");
        assert!(!dir.path().join(FILE).exists());
    }
}
