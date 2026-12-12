//! The tunnel to a server of the person's openrustbot.com account, for the iPhone app, behind a C interface.
//!
//! The app signs in to the account and lists its servers itself, over plain HTTPS. To open one it hands this library
//! the account's sign-in, the server's id and the phone's Ed25519 key; the relay's client keeps a WebRTC connection
//! to the server and a port on the phone's loopback that carries the app's requests, the same way the desktop opens
//! one. The app then talks to `http://127.0.0.1:<port>` with the session the tunnel names, asking again after each
//! lost connection, since a tunnel made again has another port and session.
//!
//! Every string crosses as UTF-8 and every answer is JSON the app frees with [`lb_string_free`].

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;

use relay::SigningKey;
use relay::account::{Account, DEFAULT_ACCOUNT, ServerTickets};
use relay::keeper::{self, Kept, State, Trouble};
use relay::proof::Denial;
use serde_json::{Value, json};

/// The tunnels run on a runtime of their own, which lives as long as the app: a tunnel outlives the call that made it.
static RUNTIME: LazyLock<std::io::Result<tokio::runtime::Runtime>> =
    LazyLock::new(|| tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("tunnel").enable_all().build());

/// The tunnels kept now, by the handle the app was given.
static KEPT: LazyLock<Mutex<HashMap<u64, Kept>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static NEXT: Mutex<u64> = Mutex::new(1);

fn text(p: *const c_char) -> Option<String> {
    if p.is_null() {
        return None;
    }
    // SAFETY: the app passes a NUL-terminated UTF-8 string that stays valid for the call.
    let s = unsafe { CStr::from_ptr(p) }.to_str().ok()?.trim().to_owned();
    (!s.is_empty()).then_some(s)
}

fn answer(v: &Value) -> *mut c_char {
    CString::new(v.to_string()).map_or(std::ptr::null_mut(), CString::into_raw)
}

/// Why there is no tunnel, as a code the app puts in words of its own language.
fn trouble(t: &Trouble) -> Value {
    let (code, why) = match t {
        Trouble::Offline => ("offline", None),
        Trouble::Denied(Denial::Ticket) => ("ticket", None),
        Trouble::Denied(Denial::Proof) => ("proof", None),
        Trouble::Denied(Denial::Access | Denial::Revoked) => ("access", None),
        Trouble::Denied(Denial::Expired) => ("expired", None),
        Trouble::Denied(Denial::Busy) => ("busy", None),
        Trouble::NotTheServer => ("notTheServer", None),
        Trouble::Silent => ("silent", None),
        Trouble::SignedOut => ("signedOut", None),
        Trouble::NoAccess => ("noAccess", None),
        Trouble::Failed(why) => ("failed", Some(why.clone())),
    };
    json!({ "code": code, "why": why })
}

fn state(s: &State) -> Value {
    match s {
        State::Connecting => json!({ "state": "connecting" }),
        State::Up { base, token } => json!({ "state": "up", "base": base, "token": token }),
        State::Down(t) => json!({ "state": "down", "trouble": trouble(t) }),
        State::Over(t) => json!({ "state": "over", "trouble": trouble(t) }),
    }
}

/// The thumbprint the account binds tickets to, for the 32-byte Ed25519 seed `key`; the app shows no use for it, but a
/// test of the phone's key against the desktop's reads it.
///
/// # Safety
/// `key` points to 32 readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lb_key_thumbprint(key: *const u8) -> *mut c_char {
    if key.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: the caller passes 32 readable bytes.
    let seed: [u8; 32] = unsafe { *key.cast::<[u8; 32]>() };
    let signing = SigningKey::from_bytes(&seed);
    answer(&json!(relay::proof::thumbprint(&relay::proof::public_key(&signing))))
}

/// Starts keeping a tunnel to the account's server `server` and returns its handle, or 0 when it cannot start.
/// `relay_url` and `account_url` may be null or empty for openrustbot.com's own; `device` names the phone to the server.
///
/// # Safety
/// The strings are NUL-terminated UTF-8 or null; `key` points to the 32-byte Ed25519 seed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lb_tunnel_open(
    relay_url: *const c_char,
    account_url: *const c_char,
    account_token: *const c_char,
    server: *const c_char,
    key: *const u8,
    device: *const c_char,
) -> u64 {
    let (Some(token), Some(server)) = (text(account_token), text(server)) else { return 0 };
    if key.is_null() {
        return 0;
    }
    // SAFETY: the caller passes 32 readable bytes.
    let seed: [u8; 32] = unsafe { *key.cast::<[u8; 32]>() };
    let key = SigningKey::from_bytes(&seed);
    let relay = text(relay_url).unwrap_or_else(|| relay::signal::DEFAULT_RELAY.to_owned());
    let account = text(account_url).unwrap_or_else(|| DEFAULT_ACCOUNT.to_owned());
    let device = text(device).unwrap_or_else(|| "iPhone".to_owned());
    let Ok(rt) = RUNTIME.as_ref() else { return 0 };
    relay::install_default_crypto();
    let Ok(account) = Account::new(&account, Some(token)) else { return 0 };
    let kept = rt.block_on(async move {
        let tickets = std::sync::Arc::new(ServerTickets::new(account, &server, &key));
        keeper::keep(relay, key, device, tickets, Default::default())
    });
    let mut next = NEXT.lock().unwrap_or_else(PoisonError::into_inner);
    let handle = *next;
    *next += 1;
    KEPT.lock().unwrap_or_else(PoisonError::into_inner).insert(handle, kept);
    handle
}

/// Where the tunnel stands: `{"state":"connecting"}`, `{"state":"up","base":…,"token":…}`, or `"down"`/`"over"` with
/// `{"trouble":{"code":…,"why":…}}`. With `wait_ms` above 0 it first waits that long for the tunnel to leave
/// "connecting", for an app that has nothing to show until it is up. Null for a handle not kept.
#[unsafe(no_mangle)]
pub extern "C" fn lb_tunnel_state(handle: u64, wait_ms: u64) -> *mut c_char {
    let watch = KEPT.lock().unwrap_or_else(PoisonError::into_inner).get(&handle).map(Kept::watch);
    let Some(mut watch) = watch else { return std::ptr::null_mut() };
    if wait_ms > 0
        && let Ok(rt) = RUNTIME.as_ref()
    {
        rt.block_on(async {
            let _ = tokio::time::timeout(Duration::from_millis(wait_ms), watch.wait_for(|s| *s != State::Connecting)).await;
        });
    }
    let now = watch.borrow().clone();
    answer(&state(&now))
}

/// Ends the tunnel; its handle is no longer kept.
#[unsafe(no_mangle)]
pub extern "C" fn lb_tunnel_close(handle: u64) {
    let gone = KEPT.lock().unwrap_or_else(PoisonError::into_inner).remove(&handle);
    // Dropped on the tunnel's runtime, where its connection can close.
    if let (Some(kept), Ok(rt)) = (gone, RUNTIME.as_ref()) {
        rt.spawn(async move { drop(kept) });
    }
}

/// Frees a string this library returned.
///
/// # Safety
/// `s` is null or a string this library returned and the app has not freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lb_string_free(s: *mut c_char) {
    if !s.is_null() {
        // SAFETY: made by `CString::into_raw` here and freed once.
        drop(unsafe { CString::from_raw(s) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_and_troubles_are_told_as_codes() {
        assert_eq!(state(&State::Connecting), json!({ "state": "connecting" }));
        assert_eq!(state(&State::Up { base: "http://127.0.0.1:5".into(), token: "t".into() })["base"], "http://127.0.0.1:5");
        assert_eq!(state(&State::Over(Trouble::SignedOut))["trouble"]["code"], "signedOut");
        assert_eq!(state(&State::Down(Trouble::Failed("lost".into())))["trouble"]["why"], "lost");
        assert_eq!(lb_tunnel_state(999, 0), std::ptr::null_mut());
    }
}
