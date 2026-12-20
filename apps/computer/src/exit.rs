//! The way out to the web for a computer's browser. Some sites refuse a data centre's address outright, a person's
//! click included, and let the same browser in from a home connection; the bot's owner can offer their own computer
//! for that from the desktop app. Each sandbox's browser is given a SOCKS5 proxy on a port of its own here, carried
//! into the sandbox by pasta, so the port tells which computer a connection comes from. Each connection is asked of
//! the server, which carries it through the owner's computer when they offer one; otherwise it leaves from here, as it
//! did before.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use egress::socks::{Ask, REFUSED, TIMED_OUT, Way};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

pub use egress::socks::Door;

/// The variable that tells a computer's browser where its proxy is.
pub const PROXY_ENV: &str = "ORB_BROWSER_PROXY";

/// The server waits up to half a minute for the owner's computer to connect.
const ASK: Duration = Duration::from_secs(35);

/// Opens the proxy of the computer `name`, asking the server through `server`. None when no port could be had: the
/// computer's browser then goes out from here directly.
pub async fn door(name: &str, server: Option<PathBuf>) -> Option<Door> {
    let name = name.to_owned();
    let ask: Ask = Arc::new(move |host, port| {
        let (name, server) = (name.clone(), server.clone());
        Box::pin(async move {
            match server {
                Some(server) => ask_server(&server, &name, &host, port).await,
                None => Way::Here,
            }
        })
    });
    Door::open(ask).await
}

/// The time zone the server gives computer `name` as it starts (that of its owner's computer while that is the way out);
/// none when the server does not answer at once, and the computer keeps the zone it was made with.
pub async fn zone(server: &Path, name: &str) -> Option<String> {
    let asked = async {
        let mut s = UnixStream::connect(server).await.ok()?;
        let line = serde_json::json!({ "computer": name, "zone": true }).to_string() + "\n";
        s.write_all(line.as_bytes()).await.ok()?;
        let mut answer = String::new();
        (&mut s).take(64).read_to_string(&mut answer).await.ok()?;
        let zone = answer.lines().next()?.trim().to_owned();
        let named = !zone.is_empty() && !zone.starts_with(['/', '.']) && !zone.contains("..");
        // Only a zone this machine knows: an unknown name would leave the computer's clock on UTC without a word.
        let known = Path::new("/usr/share/zoneinfo").join(&zone).is_file();
        (named && known && zone.chars().all(|c| c.is_ascii_alphanumeric() || "/_+-".contains(c))).then_some(zone)
    };
    tokio::time::timeout(Duration::from_secs(3), asked).await.ok().flatten()
}

/// Asks the server where one connection goes: through the owner's computer (`ok`, the bytes after it), failed there
/// (`timeout`, `failed`), or from here (any other answer, or none).
async fn ask_server(server: &Path, name: &str, host: &str, port: u16) -> Way {
    let asked = async {
        let mut s = UnixStream::connect(server).await.ok()?;
        let line = serde_json::json!({ "computer": name, "host": host, "port": port }).to_string() + "\n";
        s.write_all(line.as_bytes()).await.ok()?;
        // Read up to the line's end only: the connection's own bytes follow it.
        let mut answer = Vec::new();
        loop {
            let b = s.read_u8().await.ok()?;
            if b == b'\n' || answer.len() > 32 {
                break;
            }
            answer.push(b);
        }
        Some(match answer.as_slice() {
            b"ok" => Way::Through(Box::new(s)),
            b"timeout" => Way::Failed(TIMED_OUT),
            b"failed" => Way::Failed(REFUSED),
            _ => Way::Here,
        })
    };
    tokio::time::timeout(ASK, asked).await.ok().flatten().unwrap_or(Way::Here)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egress::socks::{NOT_ALLOWED, OK};
    use tokio::net::{TcpListener, TcpStream, UnixListener};

    async fn echo_upper() -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0u8; 5];
                    s.read_exact(&mut buf).await.unwrap();
                    s.write_all(&buf.to_ascii_uppercase()).await.unwrap();
                });
            }
        });
        port
    }

    /// Connects through the door to `port` on this machine, by name, and sends `hello`: the reply code, and what came
    /// back when it is [`OK`].
    async fn through(door: &Door, port: u16) -> (u8, Vec<u8>) {
        let mut s = TcpStream::connect(("127.0.0.1", door.port)).await.unwrap();
        s.write_all(&[5, 1, 0]).await.unwrap();
        let mut greeting = [0u8; 2];
        s.read_exact(&mut greeting).await.unwrap();
        assert_eq!(greeting, [5, 0]);
        let name = b"localhost";
        let mut ask = vec![5, 1, 0, 3, name.len() as u8];
        ask.extend_from_slice(name);
        ask.extend_from_slice(&port.to_be_bytes());
        s.write_all(&ask).await.unwrap();
        let mut answer = [0u8; 10];
        s.read_exact(&mut answer).await.unwrap();
        if answer[1] != OK {
            return (answer[1], vec![]);
        }
        s.write_all(b"hello").await.unwrap();
        let mut back = vec![0u8; 5];
        s.read_exact(&mut back).await.unwrap();
        (OK, back)
    }

    // A connection that leaves from here never reaches this machine: the sandbox is kept off its services, the
    // server's loopback port among them, and the door runs beside them. A site here is so refused, not connected to.
    #[tokio::test]
    async fn without_the_server_a_connection_leaves_from_here_but_never_to_this_machine() {
        let port = echo_upper().await;
        let door = door("openrustbot-b", Some(PathBuf::from("/nonexistent/egress"))).await.unwrap();
        assert_eq!(through(&door, port).await, (NOT_ALLOWED, vec![]));
    }

    #[tokio::test]
    async fn the_server_is_asked_with_the_computer_and_carries_the_bytes_when_it_says_ok() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("egress");
        let server = UnixListener::bind(&path).unwrap();
        tokio::spawn(async move {
            let (mut s, _) = server.accept().await.unwrap();
            let mut line = Vec::new();
            loop {
                let b = s.read_u8().await.unwrap();
                if b == b'\n' {
                    break;
                }
                line.push(b);
            }
            let asked: serde_json::Value = serde_json::from_slice(&line).unwrap();
            assert_eq!(asked["computer"], "openrustbot-b");
            assert_eq!(asked["host"], "localhost");
            s.write_all(b"ok\n").await.unwrap();
            let mut buf = [0u8; 5];
            s.read_exact(&mut buf).await.unwrap();
            s.write_all(b"OWNER").await.unwrap();
        });
        let door = door("openrustbot-b", Some(path)).await.unwrap();
        assert_eq!(through(&door, 9).await, (OK, b"OWNER".to_vec()));
    }

    #[tokio::test]
    async fn a_server_without_the_owners_computer_sends_it_out_from_here_but_never_to_this_machine() {
        let port = echo_upper().await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("egress");
        let server = UnixListener::bind(&path).unwrap();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = server.accept().await {
                let _ = s.write_all(b"unavailable\n").await;
            }
        });
        let door = door("openrustbot-b", Some(path)).await.unwrap();
        assert_eq!(through(&door, port).await, (NOT_ALLOWED, vec![]));
    }

    /// The server's answer becomes the computer's zone only when it is a zone's name; no server, no zone.
    #[tokio::test]
    async fn a_computer_takes_the_zone_the_server_names_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        for (said, kept) in [("Europe/Istanbul\n", Some("Europe/Istanbul")), ("../../etc/passwd\n", None), ("unknown\n", None), ("\n", None), ("a b\n", None)] {
            let path = dir.path().join("door");
            let _ = std::fs::remove_file(&path);
            let l = UnixListener::bind(&path).unwrap();
            let answer = said.to_owned();
            tokio::spawn(async move {
                let (mut s, _) = l.accept().await.unwrap();
                let mut line = [0u8; 1];
                while s.read_exact(&mut line).await.is_ok() && line[0] != b'\n' {}
                s.write_all(answer.as_bytes()).await.unwrap();
            });
            assert_eq!(zone(&path, "openrustbot-x").await.as_deref(), kept, "{said}");
        }
        assert_eq!(zone(&dir.path().join("none"), "openrustbot-x").await, None);
    }
}
