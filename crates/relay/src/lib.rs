//! The way to a server through the openrustbot.com relay, for a server with no address of its own. The server keeps a
//! socket to the relay; a device asks the account for a ticket, meets the server at the relay, and the two open a
//! WebRTC connection that carries the device's TCP connections to the server's API. Neither end trusts the relay:
//! each proves itself over the DTLS fingerprints of the connection they actually have (see [`proof`]).

pub mod account;
mod channel;
pub mod client;
pub mod host;
pub mod keeper;
pub mod peer;
pub mod proof;
pub mod signal;

pub use ed25519_dalek::SigningKey;

/// Makes the relay's crypto the process's default for rustls, unless one is set already. Linking this crate gives
/// a program's HTTP client rustls without a provider of its own (the desktop app's); such a client panics when it is
/// built unless a default is installed first.
pub fn install_default_crypto() {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// `wait` made a fifth longer or shorter at random: the many hosts and devices that lost the relay together (it
/// restarted) then come back one after another instead of all in the same instant.
pub(crate) fn spread(wait: std::time::Duration) -> std::time::Duration {
    wait.mul_f64(rand::random_range(0.8..1.2))
}
