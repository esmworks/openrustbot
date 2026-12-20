//! The way out for the headless browser a server elsewhere starts for a bot. Its address is a data centre's, which some
//! bot guards refuse before the page loads; while the bot's owner offers their own computer from the desktop app
//! (`exit_link`), the browser's connections leave from there instead, as a computer's browser's do. Each connection is
//! asked about on its own, so one made while no computer is offered leaves from here, as it always did, and the next
//! one goes through the computer once it is there. The desktop app's own server needs none of this: it runs on the
//! person's computer and its browser already leaves from home.

use std::sync::Arc;

use anyhow::Context;

use egress::Code;
use egress::socks::{Ask, Door, NOT_ALLOWED, Pipe, TIMED_OUT, UNREACHABLE, Way};

use crate::App;
use crate::exit_link::Exits;

/// Where the computer's socket folder is inside a computer the server drives with Docker itself.
pub(crate) const COMPUTER_FOLDER: &str = "/run/orb-exit";
/// Tells the computer's browser where its socket is (`orb-browser`).
pub(crate) const COMPUTER_SOCKET_ENV: &str = "ORB_EXIT_SOCKET";
const SOCKET: &str = "sock";

/// The door the headless browser the server starts for `bot` goes out through, given to `command` with the clock of
/// the place its connections leave from, as a computer's (`computer::zone_for`): a page that compares the address's
/// country with the browser's time zone would otherwise see two places. None on the desktop app's own server, whose
/// browser leaves from the person's computer already. A browser on a server without a door would reach the server's
/// own ports and network for the bot, so it is not started.
pub(crate) async fn for_launch(app: &App, bot: &str, command: &mut tokio::process::Command) -> anyhow::Result<Option<Door>> {
    if app.config.local {
        return Ok(None);
    }
    let owner = app.hub.bot_owner(bot);
    if let Some(owner) = &owner {
        command.env("TZ", crate::computer::zone_for(app, owner).await);
    }
    let door = door(app.exits.clone(), owner.unwrap_or_default()).await.context("The browser has no way out to the web here, so it was not started.")?;
    command.args(args(&door));
    Ok(Some(door))
}

/// The proxy for a browser of a bot of `owner`'s; none when no port could be had. Its connections go out as a
/// computer's do (`public_ask`): a page the bot opens must not reach the server's own ports, the other bots' DevTools
/// or the cloud's metadata service, which the server could reach for it.
pub(crate) async fn door(exits: Arc<Exits>, owner: String) -> Option<Door> {
    Door::open(public_ask(exits, owner)).await
}

/// The proxy for the computer of a bot of `owner`'s that the server drives with Docker itself: a socket in `folder`,
/// which is given to that computer alone (a port on Docker's shared network would be open to every bot's computer,
/// and so to their owners' computers too). The computer reaches it from a port of its own (`orb-browser`). None when
/// the socket could not be made: the computer's browser then goes out from here.
/// Each connection of a bot's browser through `owner`'s computer while they offer one; otherwise from here, but only
/// to the public web. The server would otherwise reach for the bot what its container cannot: the server's own port
/// on the loopback, and anything else on this machine or its network.
fn public_ask(exits: Arc<Exits>, owner: String) -> Ask {
    Arc::new(move |host, port| {
        let (exits, owner) = (exits.clone(), owner.clone());
        Box::pin(async move {
            match Way::of(exits.dial(&owner, &host, port).await.map(|s| Box::new(s) as Box<dyn Pipe>)) {
                Way::Here if exits.reaches_this_machine() => Way::Here,
                Way::Here => match egress::public::dial_any_port(&host, port).await {
                    Ok(s) => Way::Through(Box::new(s)),
                    Err((Code::Refused, _)) => Way::Failed(NOT_ALLOWED),
                    Err((Code::Timeout, _)) => Way::Failed(TIMED_OUT),
                    Err(_) => Way::Failed(UNREACHABLE),
                },
                way => way,
            }
        })
    })
}

pub(crate) fn computer_door(exits: Arc<Exits>, owner: String, folder: &std::path::Path) -> Option<Door> {
    #[cfg(unix)]
    {
        std::fs::create_dir_all(folder).ok()?;
        Door::open_unix(&folder.join(SOCKET), public_ask(exits, owner))
    }
    #[cfg(not(unix))]
    {
        let _ = (exits, owner, folder);
        None
    }
}

/// What a computer is made with to use the door in `folder`: the folder, read-only, and where the socket is in it.
pub(crate) fn computer_args(folder: &std::path::Path) -> [String; 4] {
    [
        "-v".to_owned(),
        format!("{}:{COMPUTER_FOLDER}:ro", folder.display()),
        "-e".to_owned(),
        format!("{COMPUTER_SOCKET_ENV}={COMPUTER_FOLDER}/{SOCKET}"),
    ]
}

/// What the browser is started with to use `door`: every connection through it, the loopback's too (Chromium sends
/// those past a proxy unless told, and the door is what refuses them), and WebRTC kept to it, or a page would still
/// see the server's address over UDP.
pub(crate) fn args(door: &Door) -> [String; 3] {
    [
        format!("--proxy-server={}", door.address()),
        "--proxy-bypass-list=<-loopback>".to_owned(),
        "--force-webrtc-ip-handling-policy=disable_non_proxied_udp".to_owned(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    async fn echo_upper() -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0u8; 5];
                    if s.read_exact(&mut buf).await.is_ok() {
                        let _ = s.write_all(&buf.to_ascii_uppercase()).await;
                    }
                });
            }
        });
        port
    }

    /// Asks the proxy on `door` for `host:port` by name, as Chromium does, and gives the SOCKS reply code with the
    /// answer to `hello` when the connection was made.
    async fn hello_to(door: &Door, host: &str, port: u16) -> (u8, Vec<u8>) {
        let mut s = TcpStream::connect(("127.0.0.1", door.port)).await.unwrap();
        s.write_all(&[5, 1, 0]).await.unwrap();
        let mut greeting = [0u8; 2];
        s.read_exact(&mut greeting).await.unwrap();
        let mut ask = vec![5, 1, 0, 3, host.len() as u8];
        ask.extend_from_slice(host.as_bytes());
        ask.extend_from_slice(&port.to_be_bytes());
        s.write_all(&ask).await.unwrap();
        let mut answer = [0u8; 10];
        s.read_exact(&mut answer).await.unwrap();
        if answer[1] != egress::socks::OK {
            return (answer[1], vec![]);
        }
        s.write_all(b"hello").await.unwrap();
        let mut back = vec![0u8; 5];
        s.read_exact(&mut back).await.unwrap();
        (answer[1], back)
    }

    async fn hello(door: &Door, port: u16) -> Vec<u8> {
        let (code, back) = hello_to(door, "localhost", port).await;
        assert_eq!(code, egress::socks::OK);
        back
    }

    /// A page the bot opens cannot reach the server's own port, nor anything else on this machine or its network,
    /// while its owner offers no computer.
    #[tokio::test]
    async fn without_the_owners_computer_the_browser_never_reaches_this_machine() {
        let port = echo_upper().await;
        let door = door(Arc::new(Exits::default()), "p1".into()).await.unwrap();
        for host in ["localhost", "127.0.0.1", "169.254.169.254", "10.0.0.1", "[::1]"] {
            assert_eq!(hello_to(&door, host, port).await.0, NOT_ALLOWED, "{host}");
        }
    }

    #[tokio::test]
    async fn the_browser_is_told_the_proxy_and_kept_to_it_for_the_loopback_and_webrtc() {
        let door = door(Arc::new(Exits::default()), "p1".into()).await.unwrap();
        let [proxy, loopback, webrtc] = args(&door);
        assert_eq!(proxy, format!("--proxy-server=socks5://127.0.0.1:{}", door.port));
        assert_eq!(loopback, "--proxy-bypass-list=<-loopback>");
        assert_eq!(webrtc, "--force-webrtc-ip-handling-policy=disable_non_proxied_udp");
    }

    /// The owner's computer, as the desktop app is: the far end of a link, which connects wherever it is asked to
    /// `port` on this machine.
    fn owners_computer(exits: &Exits, person: &str, port: u16) {
        let dial: egress::Dial = Arc::new(move |_, _| Box::pin(async move { TcpStream::connect(("127.0.0.1", port)).await.map_err(|_| egress::Code::Failed) }));
        let (near, mut near_frames) = egress::Mux::new(None);
        let (far, mut far_frames) = egress::Mux::new(Some(dial));
        let (n, f) = (near.clone(), far.clone());
        tokio::spawn(async move {
            while let Some(frame) = near_frames.recv().await {
                f.receive(&frame);
            }
        });
        tokio::spawn(async move {
            while let Some(frame) = far_frames.recv().await {
                n.receive(&frame);
            }
        });
        exits.attach_for_tests(person, near);
    }

    #[test]
    fn a_computer_is_given_its_folder_read_only_and_told_where_the_socket_is() {
        let args = computer_args(std::path::Path::new("/data/computer-exits/b1"));
        assert_eq!(args, ["-v", "/data/computer-exits/b1:/run/orb-exit:ro", "-e", "ORB_EXIT_SOCKET=/run/orb-exit/sock"].map(String::from));
    }

    #[tokio::test]
    async fn a_computers_socket_carries_its_owners_connections_through_their_computer() {
        let owner = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let owner_port = owner.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = owner.accept().await {
                let mut buf = [0u8; 5];
                if s.read_exact(&mut buf).await.is_ok() {
                    let _ = s.write_all(b"OWNER").await;
                }
            }
        });
        let exits = Arc::new(Exits::default());
        owners_computer(&exits, "p1", owner_port);
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("b1");
        let _door = computer_door(exits, "p1".into(), &folder).unwrap();
        let mut s = tokio::net::UnixStream::connect(folder.join(SOCKET)).await.unwrap();
        s.write_all(&[5, 1, 0]).await.unwrap();
        let mut greeting = [0u8; 2];
        s.read_exact(&mut greeting).await.unwrap();
        let mut asked = vec![5, 1, 0, 3, 11];
        asked.extend_from_slice(b"example.com");
        asked.extend_from_slice(&443u16.to_be_bytes());
        s.write_all(&asked).await.unwrap();
        let mut answer = [0u8; 10];
        s.read_exact(&mut answer).await.unwrap();
        assert_eq!(answer[1], egress::socks::OK);
        s.write_all(b"hello").await.unwrap();
        let mut back = [0u8; 5];
        s.read_exact(&mut back).await.unwrap();
        assert_eq!(&back, b"OWNER");
    }

    /// Asks the computer socket in `folder` for `host:port` by name and gives the SOCKS reply code.
    async fn ask_socket(folder: &std::path::Path, host: &str, port: u16) -> u8 {
        let mut s = tokio::net::UnixStream::connect(folder.join(SOCKET)).await.unwrap();
        s.write_all(&[5, 1, 0]).await.unwrap();
        let mut greeting = [0u8; 2];
        s.read_exact(&mut greeting).await.unwrap();
        let mut asked = vec![5, 1, 0, 3, host.len() as u8];
        asked.extend_from_slice(host.as_bytes());
        asked.extend_from_slice(&port.to_be_bytes());
        s.write_all(&asked).await.unwrap();
        let mut answer = [0u8; 10];
        s.read_exact(&mut answer).await.unwrap();
        answer[1]
    }

    /// A bot in its container cannot reach the server's own port, nor anything else on this machine, through its
    /// socket: not while its owner offers no computer, and not when the owner's computer refuses a private address and
    /// it would otherwise go out from here.
    #[tokio::test]
    async fn a_computers_socket_never_reaches_this_machine_for_the_bot() {
        let server_port = echo_upper().await;
        let dir = tempfile::tempdir().unwrap();
        let alone = dir.path().join("b1");
        let _alone = computer_door(Arc::new(Exits::default()), "p1".into(), &alone).unwrap();
        assert_eq!(ask_socket(&alone, "127.0.0.1", server_port).await, NOT_ALLOWED);
        assert_eq!(ask_socket(&alone, "localhost", server_port).await, NOT_ALLOWED);

        let exits = Arc::new(Exits::default());
        let refusing: egress::Dial = Arc::new(|_, _| Box::pin(async { Err(Code::Refused) }));
        let (near, mut near_frames) = egress::Mux::new(None);
        let (far, mut far_frames) = egress::Mux::new(Some(refusing));
        let (n, f) = (near.clone(), far.clone());
        tokio::spawn(async move {
            while let Some(frame) = near_frames.recv().await {
                f.receive(&frame);
            }
        });
        tokio::spawn(async move {
            while let Some(frame) = far_frames.recv().await {
                n.receive(&frame);
            }
        });
        exits.attach_for_tests("p2", near);
        let offered = dir.path().join("b2");
        let _offered = computer_door(exits, "p2".into(), &offered).unwrap();
        assert_eq!(ask_socket(&offered, "127.0.0.1", server_port).await, NOT_ALLOWED);
    }

    #[tokio::test]
    async fn while_the_owner_offers_a_computer_the_browser_goes_out_from_there_and_another_persons_does_not() {
        let here = echo_upper().await;
        let owner = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let owner_port = owner.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = owner.accept().await {
                let mut buf = [0u8; 5];
                if s.read_exact(&mut buf).await.is_ok() {
                    let _ = s.write_all(b"OWNER").await;
                }
            }
        });
        let exits = Arc::new(Exits::default());
        owners_computer(&exits, "p1", owner_port);
        let mine = door(exits.clone(), "p1".into()).await.unwrap();
        assert_eq!(hello(&mine, here).await, b"OWNER");
        let theirs = door(exits, "p2".into()).await.unwrap();
        assert_eq!(hello_to(&theirs, "localhost", here).await.0, NOT_ALLOWED, "not through p1's computer, nor to this machine");
    }
}
