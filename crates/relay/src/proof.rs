//! Who is on the other end of a WebRTC connection. The relay carries the handshake, so it could put itself between
//! the two; both ends therefore sign the DTLS fingerprints of the connection they actually have. The device signs
//! with the key its ticket names (`cnf.jkt`), the server with the key the account registered for it (`hkey`). A relay
//! that made its own DTLS connection to either side has other fingerprints and neither key.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use ed25519_dalek::{Signature, Signer as _, SigningKey, Verifier as _, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

const PROOF_CONTEXT: &str = "openrustbot-tunnel-proof-v1";
const HOST_PROOF_CONTEXT: &str = "openrustbot-tunnel-host-v1";

/// Messages on the `ctl` channel. The device sends `auth`; the server answers `challenge` first and after every
/// accepted proof, `ok` when a proof is accepted, and `denied` before it closes.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Ctl {
    /// Sign this nonce with the next ticket.
    Challenge { nonce: String },
    /// A ticket for this server and person, the device's Ed25519 public key (raw, base64url) whose thumbprint is the
    /// ticket's `cnf.jkt`, that key's signature over [`proof_message`], a nonce for the server to sign, and the name
    /// the server lists the device's session under.
    Auth {
        ticket: String,
        key: String,
        sig: String,
        cnonce: String,
        #[serde(default)]
        device: String,
    },
    /// The proof was accepted. `sig` is the server's signature over [`host_proof_message`]; `token` is the device
    /// session the tunnelled requests carry; the next proof is due within `refresh_in` seconds.
    Ok {
        #[serde(rename = "refreshIn")]
        refresh_in: u64,
        sig: String,
        token: String,
    },
    Denied { code: Denial },
}

/// Why the server refuses or closes a connection.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[serde(rename_all = "lowercase")]
pub enum Denial {
    /// The ticket is wrong, spent, or for another server.
    #[error("the server refused the ticket")]
    Ticket,
    /// The signature does not match the ticket's key or this connection.
    #[error("the server refused the proof")]
    Proof,
    /// The person no longer has access.
    #[error("no access to this server")]
    Access,
    /// No fresh ticket came in time.
    #[error("no fresh ticket came in time")]
    Expired,
    /// The account took access away.
    #[error("access was taken away")]
    Revoked,
    #[error("the server is busy")]
    Busy,
}

/// DTLS fingerprints as both ends compare them: the hash name in lower case, a space, the hex bytes in upper case
/// joined by colons. SDP writers differ in case and spacing.
pub fn normalize_fingerprint(fp: &str) -> Option<String> {
    let mut parts = fp.split_whitespace();
    let (hash, hex) = (parts.next()?, parts.next()?);
    if parts.next().is_some()
        || !hash.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        || !hex.chars().all(|c| c.is_ascii_hexdigit() || c == ':')
    {
        return None;
    }
    Some(format!("{} {}", hash.to_ascii_lowercase(), hex.to_ascii_uppercase()))
}

/// The `a=fingerprint:` of an SDP, normalized; `None` when it has none, or several that differ. A proof signs one
/// fingerprint, so a description that names others beside it, which a DTLS stack might accept the certificate of, is
/// not taken.
pub fn sdp_fingerprint(sdp: &str) -> Option<String> {
    let mut found: Option<String> = None;
    for line in sdp.lines() {
        let Some(fp) = line.trim().strip_prefix("a=fingerprint:") else { continue };
        let fp = normalize_fingerprint(fp)?;
        match &found {
            Some(first) if *first != fp => return None,
            Some(_) => {}
            None => found = Some(fp),
        }
    }
    found
}

/// What the device's key signs: the ticket, both fingerprints and the server's nonce.
pub fn proof_message(ticket: &str, client_fp: &str, server_fp: &str, nonce: &str) -> Vec<u8> {
    [PROOF_CONTEXT, ticket, client_fp, server_fp, nonce].join("\n").into_bytes()
}

/// What the server's key signs: both fingerprints and the device's nonce.
pub fn host_proof_message(client_fp: &str, server_fp: &str, cnonce: &str) -> Vec<u8> {
    [HOST_PROOF_CONTEXT, client_fp, server_fp, cnonce].join("\n").into_bytes()
}

/// The RFC 7638 thumbprint of an Ed25519 public key (raw, base64url): what a ticket's `cnf.jkt` holds.
pub fn thumbprint(x: &str) -> String {
    B64.encode(Sha256::digest(format!(r#"{{"crv":"Ed25519","kty":"OKP","x":"{x}"}}"#)))
}

/// An Ed25519 public key, raw, base64url.
pub fn public_key(key: &SigningKey) -> String {
    B64.encode(key.verifying_key().to_bytes())
}

pub fn sign(key: &SigningKey, message: &[u8]) -> String {
    B64.encode(key.sign(message).to_bytes())
}

/// Whether `sig` (base64url) is `key`'s (raw, base64url) signature over `message`.
pub fn verify(key: &str, message: &[u8], sig: &str) -> bool {
    let (Ok(key), Ok(sig)) = (B64.decode(key), B64.decode(sig)) else { return false };
    let (Ok(key), Ok(sig)) = (<[u8; 32]>::try_from(key.as_slice()), <[u8; 64]>::try_from(sig.as_slice())) else { return false };
    let Ok(key) = VerifyingKey::from_bytes(&key) else { return false };
    key.verify(message, &Signature::from_bytes(&sig)).is_ok()
}

/// A new Ed25519 key, for a device that has none yet.
pub fn new_key() -> SigningKey {
    SigningKey::from_bytes(&rand::random::<[u8; 32]>())
}

/// A random nonce for a challenge: 32 bytes, base64url.
pub fn nonce() -> String {
    B64.encode(rand::random::<[u8; 32]>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprints_compare_whatever_the_case_and_spacing() {
        assert_eq!(normalize_fingerprint("SHA-256  ab:cd:ef").as_deref(), Some("sha-256 AB:CD:EF"));
        assert_eq!(normalize_fingerprint("sha-256"), None);
        assert_eq!(normalize_fingerprint("sha-256 zz:00"), None);
        let sdp = "v=0\r\na=group:BUNDLE 0\r\na=fingerprint:sha-256 0a:1B\r\n";
        assert_eq!(sdp_fingerprint(sdp).as_deref(), Some("sha-256 0A:1B"));
        let again = "v=0\r\na=fingerprint:sha-256 0a:1B\r\nm=application 9\r\na=fingerprint:SHA-256 0A:1b\r\n";
        assert_eq!(sdp_fingerprint(again).as_deref(), Some("sha-256 0A:1B"), "the same one, written twice");
        let other = "v=0\r\na=fingerprint:sha-256 0A:1B\r\nm=application 9\r\na=fingerprint:sha-256 0A:1C\r\n";
        assert_eq!(sdp_fingerprint(other), None, "a second certificate beside the one signed");
        assert_eq!(sdp_fingerprint("v=0\r\n"), None);
    }

    #[test]
    fn the_thumbprint_is_rfc_7638s() {
        // RFC 8037, appendix A.3: the thumbprint of its example Ed25519 key.
        assert_eq!(thumbprint("11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo"), "kPrK_qmxVWaYVA9wwBF6Iuo3vVzz7TxHCTwXBygrS4k");
    }

    #[test]
    fn a_proof_holds_only_for_its_own_connection() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let x = public_key(&key);
        let sig = sign(&key, &proof_message("ticket", "sha-256 AA", "sha-256 BB", "n"));
        assert!(verify(&x, &proof_message("ticket", "sha-256 AA", "sha-256 BB", "n"), &sig));
        assert!(!verify(&x, &proof_message("ticket", "sha-256 AA", "sha-256 CC", "n"), &sig), "another server end");
        assert!(!verify(&x, &proof_message("ticket", "sha-256 AA", "sha-256 BB", "m"), &sig), "an old nonce");
        assert!(!verify(&x, b"x", "not base64!"));
    }

    #[test]
    fn ctl_messages_have_their_wire_shape() {
        let ok = serde_json::to_value(Ctl::Ok { refresh_in: 540, sig: "s".into(), token: "k".into() }).unwrap();
        assert_eq!(ok, serde_json::json!({"t": "ok", "refreshIn": 540, "sig": "s", "token": "k"}));
        let denied: Ctl = serde_json::from_str(r#"{"t":"denied","code":"revoked"}"#).unwrap();
        assert_eq!(denied, Ctl::Denied { code: Denial::Revoked });
    }
}
