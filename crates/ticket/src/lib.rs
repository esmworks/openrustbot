//! Tickets: short JWTs the account service signs (ES256) and a server checks against the service's published keys,
//! without asking it. A ticket is for one server, lives a minute and is used once.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use p256::ecdsa::signature::{Signer as _, Verifier as _};
use p256::ecdsa::{Signature, SigningKey, VerifyingKey};
use protocol::account::{TICKET_ALG, TICKET_SKEW_S, TICKET_TTL_S, TicketClaims, TicketKind};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Mutex, RwLock};

/// A public key in a JWKS.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Jwk {
    pub kty: String,
    pub crv: String,
    pub x: String,
    pub y: String,
    pub kid: String,
    pub alg: String,
    #[serde(rename = "use")]
    pub use_: String,
}

/// The keys tickets may be signed with; more than one while a key is being replaced.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Jwks {
    pub keys: Vec<Jwk>,
}

/// The account service's signing key.
pub struct Signer {
    key: SigningKey,
    kid: String,
}

impl Signer {
    /// A new random key.
    pub fn generate() -> Signer {
        loop {
            let bytes: [u8; 32] = rand::random();
            if let Ok(s) = Signer::from_bytes(&bytes) {
                return s;
            }
        }
    }

    /// The key from its 32 secret bytes.
    pub fn from_bytes(bytes: &[u8]) -> Result<Signer, String> {
        let key = SigningKey::from_slice(bytes).map_err(|_| "not a P-256 key".to_owned())?;
        let kid = thumbprint(&jwk_parts(key.verifying_key()));
        Ok(Signer { key, kid })
    }

    /// The 32 secret bytes, to keep the key.
    pub fn to_bytes(&self) -> Vec<u8> {
        self.key.to_bytes().to_vec()
    }

    pub fn kid(&self) -> &str {
        &self.kid
    }

    /// The public key, as the JWKS lists it.
    pub fn jwk(&self) -> Jwk {
        let (x, y) = jwk_parts(self.key.verifying_key());
        Jwk { kty: "EC".into(), crv: "P-256".into(), x, y, kid: self.kid.clone(), alg: TICKET_ALG.into(), use_: "sig".into() }
    }

    /// The signed ticket.
    pub fn sign(&self, claims: &TicketClaims) -> String {
        let header = serde_json::json!({ "alg": TICKET_ALG, "typ": "JWT", "kid": self.kid });
        #[expect(clippy::expect_used, reason = "the claims are plain strings and numbers, which always serialize")]
        let claims_json = serde_json::to_vec(claims).expect("claims serialize");
        let input = format!("{}.{}", B64.encode(header.to_string()), B64.encode(claims_json));
        let signature: Signature = self.key.sign(input.as_bytes());
        format!("{input}.{}", B64.encode(signature.to_bytes()))
    }
}

#[expect(clippy::expect_used, reason = "the point is asked for uncompressed, so it always has both coordinates")]
fn jwk_parts(key: &VerifyingKey) -> (String, String) {
    let point = key.to_sec1_point(false);
    (B64.encode(point.x().expect("uncompressed point")), B64.encode(point.y().expect("uncompressed point")))
}

/// RFC 7638: the SHA-256 of the key's required members in order, base64url.
fn thumbprint((x, y): &(String, String)) -> String {
    let canonical = format!(r#"{{"crv":"P-256","kty":"EC","x":"{x}","y":"{y}"}}"#);
    B64.encode(Sha256::digest(canonical.as_bytes()))
}

/// Why a ticket was refused.
#[derive(Debug, Clone, PartialEq)]
pub enum Refused {
    Malformed,
    /// Not ES256, or a `kid` the keys do not have.
    UnknownKey,
    BadSignature,
    WrongIssuer,
    /// For another server.
    WrongServer,
    WrongKind,
    Expired,
    /// Signed in the future, or for longer than a ticket lives.
    BadTimes,
    /// Seen before.
    Reused,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Refused::Malformed => "The ticket cannot be read.",
            Refused::UnknownKey => "The ticket is not signed with a known key.",
            Refused::BadSignature => "The ticket's signature does not match.",
            Refused::WrongIssuer => "The ticket is from another account service.",
            Refused::WrongServer => "The ticket is for another server.",
            Refused::WrongKind => "The ticket is not for a device.",
            Refused::Expired => "The ticket has expired.",
            Refused::BadTimes => "The ticket's times are not right; check this computer's clock.",
            Refused::Reused => "The ticket was used already.",
        };
        f.write_str(text)
    }
}

impl std::error::Error for Refused {}

/// Checks tickets for one server. Remembers the tickets it accepted until they expire.
pub struct Verifier {
    issuer: String,
    server: String,
    keys: RwLock<HashMap<String, VerifyingKey>>,
    seen: Mutex<HashMap<String, i64>>,
}

impl Verifier {
    /// The keys of a JWKS; keys of another kind are left out.
    pub fn new(issuer: &str, server: &str, jwks: &Jwks) -> Verifier {
        Verifier { issuer: issuer.into(), server: server.into(), keys: RwLock::new(keys_of(jwks)), seen: Mutex::default() }
    }

    /// Takes the keys the service publishes now, keeping the tickets already seen.
    pub fn set_keys(&self, jwks: &Jwks) {
        *self.keys.write().unwrap_or_else(std::sync::PoisonError::into_inner) = keys_of(jwks);
    }

    pub fn server(&self) -> &str {
        &self.server
    }

    /// The claims of a valid ticket at `now` (Unix seconds); it counts as used from then on.
    pub fn verify(&self, token: &str, now: i64) -> Result<TicketClaims, Refused> {
        let mut parts = token.split('.');
        let (Some(h), Some(p), Some(s), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
            return Err(Refused::Malformed);
        };
        #[derive(Deserialize)]
        struct Header {
            alg: String,
            kid: Option<String>,
        }
        let header: Header = B64.decode(h).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or(Refused::Malformed)?;
        if header.alg != TICKET_ALG {
            return Err(Refused::UnknownKey);
        }
        let key = header.kid.as_ref().and_then(|k| self.keys.read().unwrap_or_else(std::sync::PoisonError::into_inner).get(k).copied()).ok_or(Refused::UnknownKey)?;
        let signature = B64.decode(s).ok().and_then(|b| Signature::from_slice(&b).ok()).ok_or(Refused::Malformed)?;
        key.verify(format!("{h}.{p}").as_bytes(), &signature).map_err(|_| Refused::BadSignature)?;
        let claims: TicketClaims = B64.decode(p).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or(Refused::Malformed)?;
        if claims.iss != self.issuer {
            return Err(Refused::WrongIssuer);
        }
        if claims.aud != self.server {
            return Err(Refused::WrongServer);
        }
        if claims.kind != TicketKind::Client {
            return Err(Refused::WrongKind);
        }
        if claims.exp + TICKET_SKEW_S <= now {
            return Err(Refused::Expired);
        }
        if claims.iat > now + TICKET_SKEW_S || claims.exp - claims.iat > TICKET_TTL_S || claims.exp < claims.iat {
            return Err(Refused::BadTimes);
        }
        let mut seen = self.seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        seen.retain(|_, exp| *exp + TICKET_SKEW_S > now);
        if seen.insert(claims.jti.clone(), claims.exp).is_some() {
            return Err(Refused::Reused);
        }
        Ok(claims)
    }
}

fn keys_of(jwks: &Jwks) -> HashMap<String, VerifyingKey> {
    jwks.keys
        .iter()
        .filter(|k| k.kty == "EC" && k.crv == "P-256" && k.alg == TICKET_ALG)
        .filter_map(|k| {
            let (x, y) = (B64.decode(&k.x).ok()?, B64.decode(&k.y).ok()?);
            // Each coordinate whole: two of other lengths that add up would read as another point.
            if x.len() != 32 || y.len() != 32 {
                return None;
            }
            let mut sec1 = vec![4u8];
            sec1.extend(x);
            sec1.extend(y);
            Some((k.kid.clone(), VerifyingKey::from_sec1_bytes(&sec1).ok()?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::account::Role;

    const NOW: i64 = 1_800_000_000;

    fn claims() -> TicketClaims {
        TicketClaims {
            iss: "https://account.example.com".into(),
            aud: "server-1".into(),
            sub: "account-1".into(),
            kind: TicketKind::Client,
            sid: "session-1".into(),
            jti: "ticket-1".into(),
            iat: NOW,
            exp: NOW + TICKET_TTL_S,
            role: Role::Member,
            mid: "member-1".into(),
            epoch: 3,
            name: Some("Ada".into()),
            person: None,
            cnf: None,
            hkey: None,
        }
    }

    fn verifier(signer: &Signer) -> Verifier {
        Verifier::new("https://account.example.com", "server-1", &Jwks { keys: vec![signer.jwk()] })
    }

    #[test]
    fn a_ticket_is_accepted_once() {
        let signer = Signer::generate();
        let v = verifier(&signer);
        let token = signer.sign(&claims());
        assert_eq!(v.verify(&token, NOW + 5).unwrap(), claims());
        assert_eq!(v.verify(&token, NOW + 6), Err(Refused::Reused));
        // The key survives being kept and read back.
        let again = Signer::from_bytes(&signer.to_bytes()).unwrap();
        assert_eq!(again.kid(), signer.kid());
        assert_eq!(v.verify(&again.sign(&TicketClaims { jti: "ticket-2".into(), ..claims() }), NOW).unwrap().jti, "ticket-2");
        // A new key is taken; the tickets seen so far stay seen.
        let next = Signer::generate();
        v.set_keys(&Jwks { keys: vec![signer.jwk(), next.jwk()] });
        assert!(v.verify(&next.sign(&TicketClaims { jti: "ticket-3".into(), ..claims() }), NOW).is_ok());
        assert_eq!(v.verify(&token, NOW + 7), Err(Refused::Reused));
    }

    #[test]
    fn wrong_tickets_are_refused() {
        let signer = Signer::generate();
        let v = verifier(&signer);
        let with = |c: TicketClaims| v.verify(&signer.sign(&c), NOW);
        assert_eq!(with(TicketClaims { aud: "server-2".into(), jti: "a".into(), ..claims() }), Err(Refused::WrongServer));
        assert_eq!(with(TicketClaims { iss: "https://evil.example.com".into(), jti: "b".into(), ..claims() }), Err(Refused::WrongIssuer));
        assert_eq!(with(TicketClaims { kind: TicketKind::Unknown, jti: "c".into(), ..claims() }), Err(Refused::WrongKind));
        let old = TicketClaims { iat: NOW - 200, exp: NOW - 140, jti: "d".into(), ..claims() };
        assert_eq!(with(old), Err(Refused::Expired));
        let ahead = TicketClaims { iat: NOW + 100, exp: NOW + 160, jti: "e".into(), ..claims() };
        assert_eq!(with(ahead), Err(Refused::BadTimes));
        let long = TicketClaims { exp: NOW + 3600, jti: "f".into(), ..claims() };
        assert_eq!(with(long), Err(Refused::BadTimes));
        // Within the skew is fine.
        let slightly_ahead = TicketClaims { iat: NOW + 20, exp: NOW + 80, jti: "g".into(), ..claims() };
        assert!(with(slightly_ahead).is_ok());

        // Another key, an altered payload, another algorithm.
        let other = Signer::generate();
        assert_eq!(v.verify(&other.sign(&claims()), NOW), Err(Refused::UnknownKey));
        let token = signer.sign(&TicketClaims { jti: "h".into(), ..claims() });
        let mut parts: Vec<&str> = token.split('.').collect();
        let altered = B64.encode(serde_json::to_vec(&TicketClaims { role: Role::Owner, jti: "h".into(), ..claims() }).unwrap());
        parts[1] = &altered;
        assert_eq!(v.verify(&parts.join("."), NOW), Err(Refused::BadSignature));
        let none = format!("{}.{}.", B64.encode(r#"{"alg":"none","kid":"x"}"#), parts[1]);
        assert_eq!(v.verify(&none, NOW), Err(Refused::UnknownKey));
        let hs = format!("{}.{}.{}", B64.encode(format!(r#"{{"alg":"HS256","kid":"{}"}}"#, signer.kid())), parts[1], parts[2]);
        assert_eq!(v.verify(&hs, NOW), Err(Refused::UnknownKey));
        assert_eq!(v.verify("not.a.ticket.at.all", NOW), Err(Refused::Malformed));
    }

    #[test]
    fn a_key_whose_coordinates_are_not_whole_is_left_out() {
        let signer = Signer::generate();
        let jwk = signer.jwk();
        let (x, y) = (B64.decode(&jwk.x).unwrap(), B64.decode(&jwk.y).unwrap());
        // The same 64 bytes, split one byte off: no longer the key as listed.
        let shifted = Jwk { x: B64.encode(&x[..31]), y: B64.encode([&x[31..], &y[..]].concat()), ..jwk.clone() };
        assert!(keys_of(&Jwks { keys: vec![shifted] }).is_empty());
        assert_eq!(keys_of(&Jwks { keys: vec![jwk] }).len(), 1);
    }
}
