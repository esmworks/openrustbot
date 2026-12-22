//! What the account service, the apps and a server agree on. People sign in to their account with a code sent to
//! their email; the account service keeps which servers each person may use, in which role, and signs short tickets
//! a server checks against its public keys (`/.well-known/jwks.json`) without asking it.

use crate::secrets::debug_without_secrets;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Where the account service publishes the keys tickets are checked against.
pub const JWKS_PATH: &str = "/.well-known/jwks.json";
/// Tickets are signed with ES256 (P-256); the header names the key in `kid`.
pub const TICKET_ALG: &str = "ES256";
/// A ticket lives a minute: enough to reach the server, little use when copied.
pub const TICKET_TTL_S: i64 = 60;
/// Clock difference tolerated when checking `iat` and `exp`.
pub const TICKET_SKEW_S: i64 = 30;
/// On the openrustbot.com account, a connection that has not shown a fresh ticket for this long is closed; a session
/// made from one of its tickets lasts as long, so a signed-out device loses the server within it even when no
/// access counter rose.
pub const TICKET_REFRESH_S: i64 = 600;
/// A pairing code shown as a QR code lives two minutes.
pub const PAIR_TTL_S: i64 = 120;
/// A server's own session for a device lasts at most this long without a new ticket, and the account service lists
/// ended device sessions for as long, so a server that was away longer still learns of every one it must end.
pub const DEVICE_LEASE_S: i64 = 30 * 24 * 3600;

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Made the server; nobody changes or removes the owner.
    Owner,
    /// Invites people and changes who may use the server.
    Admin,
    Member,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Admin => "admin",
            Role::Member => "member",
            Role::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> Role {
        match s {
            "owner" => Role::Owner,
            "admin" => Role::Admin,
            "member" => Role::Member,
            _ => Role::Unknown,
        }
    }
}

/// `POST /v1/signin/start`: a code goes to the address. The answer is the same whether or not it has an account.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StartSignIn {
    pub email: String,
}

/// `POST /v1/signin/finish`: the code from the email; the first sign-in makes the account.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FinishSignIn {
    pub email: String,
    pub code: String,
    /// What the person calls this device (`Ada's iPhone`); shown in their list of sessions.
    pub device: String,
}

debug_without_secrets!(FinishSignIn { email, device; code });

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub email: String,
    #[serde(default)]
    pub name: Option<String>,
}

/// The answer to a finished sign-in. `token` is sent as `Authorization: Bearer` from then on.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SignedIn {
    pub token: String,
    pub session: String,
    pub account: Account,
}

debug_without_secrets!(SignedIn { session, account; token });

/// `PATCH /v1/me`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EditAccount {
    pub name: String,
}

/// A device signed in to the account (`GET /v1/sessions`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceSession {
    pub id: String,
    pub device: String,
    pub created_at: i64,
    pub last_seen_at: i64,
    /// The session the request came from.
    pub current: bool,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceSessions {
    pub sessions: Vec<DeviceSession>,
}

/// `POST /v1/servers`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NewServer {
    pub name: String,
}

/// A server as one person sees it in their account.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AccountServer {
    pub id: String,
    pub name: String,
    /// The address the server reported; none until it is linked and reports one.
    #[serde(default)]
    pub url: Option<String>,
    pub role: Role,
    /// Whether the server has been linked to the account service.
    pub linked: bool,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AccountServers {
    pub servers: Vec<AccountServer>,
}

/// A one-time token the server uses to link itself (`openrustbot-server link <token>`).
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LinkToken {
    pub server: String,
    pub token: String,
    pub expires_at: i64,
}

debug_without_secrets!(LinkToken { server, expires_at; token });

/// `POST /v1/host/link`, from the server.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LinkServer {
    pub token: String,
    /// The address apps reach the server at, if it has one.
    #[serde(default)]
    pub url: Option<String>,
    /// The server's own id for its owner, so the account's owner becomes that person there.
    pub owner_person: String,
}

debug_without_secrets!(LinkServer { url, owner_person; token });

/// What a linked server keeps: `secret` is sent as `Authorization: Bearer` on `/v1/host` requests.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Linked {
    pub server: String,
    pub secret: String,
    /// The `iss` of the tickets for this server.
    pub issuer: String,
}

debug_without_secrets!(Linked { server, issuer; secret });

/// `PUT /v1/host`: the server reports where apps reach it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HostReport {
    #[serde(default)]
    pub url: Option<String>,
}

/// `GET /v1/host/access`: who may use the server now. `epoch` goes up whenever members or roles change.
/// `endedSessions` are the members' device sessions (a ticket's `sid`) that were signed out or ended within
/// [`DEVICE_LEASE_S`]; the server ends its own sessions made from them.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HostAccess {
    pub epoch: u64,
    pub members: Vec<Member>,
    #[serde(default)]
    pub ended_sessions: Vec<String>,
}

/// `PUT /v1/host/push/devices`: a server registers a phone's APNs token with the push relay. The relay keeps the
/// token; the server keeps only the `device` it answers with, which works for this server alone.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PushDeviceNew {
    /// The APNs device token, hex.
    pub token: String,
    /// The phone's language for the relay's own fixed words (`tr`, `en`); the sealed text is the server's.
    #[serde(default)]
    pub lang: Option<String>,
}

debug_without_secrets!(PushDeviceNew { lang; token });

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PushDeviceMade {
    pub device: String,
}

/// What a notice is about; the relay writes its own fixed words for it and never sees the bot's.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum PushKind {
    /// A bot finished an answer.
    Reply,
    /// A bot waits for the person: a question or a confirmation card.
    NeedsYou,
    /// A turn failed.
    Error,
    /// The person asked for a test notice.
    Test,
}

/// `POST /v1/host/push`: one notice to some of the server's devices. `sealed` is each device's text, sealed with
/// the key that phone gave the server (`PushSeal`); the relay passes it on and cannot read it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HostPush {
    pub devices: Vec<String>,
    pub kind: PushKind,
    /// Notices about one chat are grouped and replace each other on the phone.
    #[serde(default)]
    pub chat: Option<String>,
    #[serde(default)]
    pub sealed: std::collections::BTreeMap<String, String>,
}

/// What the relay did. `configured` is false when it holds no APNs key; `gone` are devices Apple no longer knows,
/// which the server forgets too.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct HostPushResult {
    pub configured: bool,
    pub sent: u32,
    #[serde(default)]
    pub gone: Vec<String>,
}

/// The phase a Live Activity shows; nothing the bot said goes in it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ActivityPhase {
    Working,
    Waiting,
    Done,
    Failed,
    Stopped,
}

/// `POST /v1/host/push/activity`: updates or ends a Live Activity the phone started, by its update token.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HostActivity {
    /// The activity's push token, hex.
    pub token: String,
    pub phase: ActivityPhase,
    /// When the work began, unix milliseconds; the phone counts the time from it.
    pub since: i64,
    /// Ends the activity instead of updating it.
    #[serde(default)]
    pub end: bool,
}

debug_without_secrets!(HostActivity { phase, since, end; token });

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct HostActivityResult {
    pub configured: bool,
    /// The token is no longer valid; the server stops sending to it.
    #[serde(default)]
    pub gone: bool,
}

/// Someone who may use a server.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    /// The membership.
    pub id: String,
    pub account: String,
    pub email: String,
    #[serde(default)]
    pub name: Option<String>,
    pub role: Role,
    /// The server's own id for this person, when known.
    #[serde(default)]
    pub person: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Members {
    pub members: Vec<Member>,
}

/// `PATCH /v1/servers/{server}/members/{member}`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EditMember {
    pub role: Role,
}

/// `POST /v1/servers/{server}/invites`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NewInvite {
    pub email: String,
    pub role: Role,
    /// The server's id for the person, when the invite is for someone it knows already.
    #[serde(default)]
    pub person: Option<String>,
}

/// An invite to a server, for one address. The person accepts it signed in with that address.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Invite {
    pub id: String,
    pub server: String,
    pub server_name: String,
    pub email: String,
    pub role: Role,
    pub expires_at: i64,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Invites {
    pub invites: Vec<Invite>,
}

/// `POST /v1/servers/{server}/tickets`: a ticket to show the server.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Ticket {
    pub token: String,
    pub expires_at: i64,
}

debug_without_secrets!(Ticket { expires_at; token });

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TicketKind {
    /// A person's device.
    Client,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// The claims of a ticket, after its signature has been checked. Times are Unix seconds.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct TicketClaims {
    /// The account service that signed it.
    pub iss: String,
    /// The server the ticket is for; every other server refuses it.
    pub aud: String,
    /// The account.
    pub sub: String,
    pub kind: TicketKind,
    /// The account session it came from.
    pub sid: String,
    /// Single use: the server remembers it until `exp` and refuses it a second time.
    pub jti: String,
    pub iat: i64,
    pub exp: i64,
    pub role: Role,
    /// The membership the role comes from.
    pub mid: String,
    /// The server's access counter when the ticket was signed.
    pub epoch: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The server's own id for the person, when the membership names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<String>,
    /// The device key the client proves it holds (RFC 7800), on the openrustbot.com account's tickets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cnf: Option<Confirmation>,
    /// The server's own Ed25519 public key (raw, base64url) as it registered it when it was linked, on the openrustbot.com
    /// account's tickets: a ticket made for a key the server no longer holds is refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hkey: Option<String>,
}

/// `cnf` of a ticket: the base64url SHA-256 thumbprint of the device's public key.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct Confirmation {
    pub jkt: String,
}

/// What a pairing QR code holds: where the server is and a one-time code it redeems for a device session, so a
/// phone pairs even when it cannot reach the account service.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PairCode {
    /// The server's address.
    pub url: String,
    /// The server's id at the account service, when it is linked.
    #[serde(default)]
    pub server: Option<String>,
    pub code: String,
}

debug_without_secrets!(PairCode { url, server; code });

/// The scheme of the apps' links: a pairing QR code, a chat's copied address, a notice opening its chat.
pub const LINK_SCHEME: &str = "openrustbot";

/// What follows `openrustbot://` in a link of these apps.
pub fn link_rest(link: &str) -> Option<&str> {
    link.strip_prefix(LINK_SCHEME)?.strip_prefix("://")
}

impl PairCode {
    /// The text of the QR code: `openrustbot://pair?url=…&code=…[&server=…]`.
    pub fn to_link(&self) -> String {
        let mut link = format!("{LINK_SCHEME}://pair?url={}&code={}", encode(&self.url), encode(&self.code));
        if let Some(s) = &self.server {
            link.push_str(&format!("&server={}", encode(s)));
        }
        link
    }

    pub fn from_link(link: &str) -> Option<PairCode> {
        let query = link_rest(link)?.strip_prefix("pair?")?;
        let (mut url, mut code, mut server) = (None, None, None);
        for pair in query.split('&') {
            let (k, v) = pair.split_once('=')?;
            let v = decode(v)?;
            match k {
                "url" => url = Some(v),
                "code" => code = Some(v),
                "server" => server = Some(v),
                _ => {}
            }
        }
        Some(PairCode { url: url?, code: code?, server })
    }
}

fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A link's value as it was before it was written into the link.
pub fn decode(s: &str) -> Option<String> {
    let mut bytes = s.bytes();
    let mut out = Vec::with_capacity(s.len());
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let hex = [bytes.next()?, bytes.next()?];
            out.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            out.push(b);
        }
    }
    String::from_utf8(out).ok()
}

/// An invite the openrustbot.com account keeps for the server (`GET /api/account/invites`), as its host routes give it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HostInvite {
    pub id: String,
    pub role: Role,
    /// None for a link that anyone may accept.
    #[serde(default)]
    pub email: Option<String>,
    pub created_at: i64,
    pub expires_at: i64,
    /// The mail with the invite did not arrive.
    #[serde(default)]
    pub undelivered: bool,
    /// The person on the server it is for.
    #[serde(default)]
    pub person: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HostInvites {
    pub invites: Vec<HostInvite>,
}

/// The answer to `POST /api/account/invites`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HostInviteMade {
    pub id: String,
    pub expires_at: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pair_code_survives_its_link() {
        let code = PairCode { url: "https://home.example.com:7420/x y".into(), server: Some("srv-1".into()), code: "AB12&=".into() };
        let link = code.to_link();
        assert!(!link.contains(' ') && link.matches('&').count() == 2, "{link}");
        assert_eq!(PairCode::from_link(&link), Some(code));
        assert_eq!(PairCode::from_link("https://example.com"), None);
        assert!(link.starts_with("openrustbot://pair?"), "{link}");
        assert_eq!(PairCode::from_link(&link.replacen("openrustbot://", "openrustbotx://", 1)), None);
        assert_eq!(Role::parse("admin"), Role::Admin);
        assert_eq!(serde_json::from_str::<Role>(r#""guest""#).unwrap(), Role::Unknown);
    }
}
