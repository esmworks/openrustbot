//! The SOCKS5 proxy a bot's browser is given, so each of its connections can be asked about one by one: carried through
//! the owner's computer when they offer it, or out from here as before. The browser in a bot's computer gets one from
//! the computer service; the headless browser a remote server starts for a bot gets one from the server itself. Both
//! only ask where a connection goes; what to do with the answer is the same and lives here.
//!
//! A connection that goes out from here never reaches this machine itself (its loopback, an address of its own): the
//! browser asking sits in a sandbox or container kept off this machine's own services, and the proxy runs beside them.
//! A connection that breaks on the way is reset for the browser too, not ended, so it does not take a response cut
//! short for a whole one.

use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

use crate::Code;

const HANDSHAKE: Duration = Duration::from_secs(10);
const CONNECT: Duration = Duration::from_secs(20);

/// SOCKS5 replies.
pub const OK: u8 = 0;
pub const NOT_ALLOWED: u8 = 2;
pub const UNREACHABLE: u8 = 4;
pub const REFUSED: u8 = 5;
pub const TIMED_OUT: u8 = 6;
pub const BAD_COMMAND: u8 = 7;
pub const BAD_ADDRESS: u8 = 8;

/// A connection that carries the bytes some other way: to the owner's computer.
pub trait Pipe: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Pipe for T {}

/// Where one connection goes.
pub enum Way {
    /// Through the owner's computer, on this pipe.
    Through(Box<dyn Pipe>),
    /// From here: the owner offers no computer, or it will not carry this connection (a port or address it does not
    /// serve, which this side may still reach as it always could). Never to this machine itself.
    Here,
    /// The owner's computer tried and could not connect; that answer is the browser's.
    Failed(u8),
}

impl Way {
    /// What an exit's answer means for the browser: only an exit that tried and failed ends the connection; one that is
    /// not there, or will not carry it, leaves it to go out from here.
    pub fn of(dialed: Result<Box<dyn Pipe>, Code>) -> Way {
        match dialed {
            Ok(pipe) => Way::Through(pipe),
            Err(Code::Unavailable | Code::Refused) => Way::Here,
            Err(Code::Timeout) => Way::Failed(TIMED_OUT),
            Err(Code::Failed) => Way::Failed(REFUSED),
        }
    }
}

/// Asks where a connection to `host:port` goes.
pub type Ask = Arc<dyn Fn(String, u16) -> Pin<Box<dyn Future<Output = Way> + Send>> + Send + Sync>;

/// Asks where a connection to `host:port` goes, knowing the address on this machine it came from: a port on the
/// loopback is open to every program here, and only the one the proxy was opened for may be let through where the
/// others may not.
pub type PeerAsk = Arc<dyn Fn(std::net::SocketAddr, String, u16) -> Pin<Box<dyn Future<Output = Way> + Send>> + Send + Sync>;

/// A browser's proxy, open until dropped.
pub struct Door {
    pub port: u16,
    task: JoinHandle<()>,
}

impl Drop for Door {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Door {
    /// Opens a proxy on a port of this machine's own, asking `ask` for each connection. None when no port could be
    /// had: the browser then goes out from here directly.
    pub async fn open(ask: Ask) -> Option<Door> {
        Door::open_for_peers(Arc::new(move |_, host, port| ask(host, port))).await
    }

    /// [`Door::open`], with each connection asked about with the address it came from.
    pub async fn open_for_peers(ask: PeerAsk) -> Option<Door> {
        let listener = TcpListener::bind("127.0.0.1:0").await.ok()?;
        let port = listener.local_addr().ok()?.port();
        let task = tokio::spawn(async move {
            loop {
                let Ok((client, peer)) = listener.accept().await else {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                };
                let ask = ask.clone();
                let ask: Ask = Arc::new(move |host, port| ask(peer, host, port));
                tokio::spawn(async move { carry(client, &ask, reset_tcp).await });
            }
        });
        Some(Door { port, task })
    }

    /// Opens a proxy on a Unix socket at `path`, for a browser in a container that has the socket's folder and nothing
    /// else of this machine: only that container can ask through it, which no port on a shared network could promise.
    /// `port` is 0. None when the socket could not be made.
    #[cfg(unix)]
    pub fn open_unix(path: &std::path::Path, ask: Ask) -> Option<Door> {
        let _ = std::fs::remove_file(path);
        let listener = tokio::net::UnixListener::bind(path).ok()?;
        let task = tokio::spawn(async move {
            loop {
                let Ok((client, _)) = listener.accept().await else {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                };
                let ask = ask.clone();
                // A Unix socket has no reset to send: the connection is only closed.
                tokio::spawn(async move { carry(client, &ask, |_| {}).await });
            }
        });
        Some(Door { port: 0, task })
    }

    pub fn address(&self) -> String {
        format!("socks5://127.0.0.1:{}", self.port)
    }
}

fn reply(code: u8) -> [u8; 10] {
    [5, code, 0, 1, 0, 0, 0, 0, 0, 0]
}

/// Greets a SOCKS5 client without sign-in and reads where it wants to connect; only CONNECT is served. None when the
/// client was refused and told so.
async fn greet<S: AsyncReadExt + AsyncWriteExt + Unpin>(s: &mut S) -> std::io::Result<Option<(String, u16)>> {
    let mut head = [0u8; 2];
    s.read_exact(&mut head).await?;
    let [version, count] = head;
    if version != 5 {
        return Err(std::io::Error::other("not SOCKS5"));
    }
    let mut methods = vec![0u8; count as usize];
    s.read_exact(&mut methods).await?;
    if !methods.contains(&0) {
        s.write_all(&[5, 0xff]).await?;
        return Ok(None);
    }
    s.write_all(&[5, 0]).await?;
    let mut request = [0u8; 4];
    s.read_exact(&mut request).await?;
    let [version, command, _, kind] = request;
    if version != 5 {
        return Err(std::io::Error::other("not SOCKS5"));
    }
    let host = match kind {
        1 => {
            let mut a = [0u8; 4];
            s.read_exact(&mut a).await?;
            std::net::Ipv4Addr::from(a).to_string()
        }
        3 => {
            let len = s.read_u8().await?;
            let mut name = vec![0u8; len as usize];
            s.read_exact(&mut name).await?;
            String::from_utf8_lossy(&name).into_owned()
        }
        4 => {
            let mut a = [0u8; 16];
            s.read_exact(&mut a).await?;
            std::net::Ipv6Addr::from(a).to_string()
        }
        _ => {
            s.write_all(&reply(BAD_ADDRESS)).await?;
            return Ok(None);
        }
    };
    let port = s.read_u16().await?;
    if command != 1 {
        s.write_all(&reply(BAD_COMMAND)).await?;
        return Ok(None);
    }
    if host.is_empty() || port == 0 {
        s.write_all(&reply(BAD_ADDRESS)).await?;
        return Ok(None);
    }
    Ok(Some((host, port)))
}

/// Makes closing a browser's connection a reset, for a connection that broke on the way.
fn reset_tcp(client: &TcpStream) {
    let _ = client.set_zero_linger();
}

/// Whether `ip` is this machine: its loopback, the unspecified address that stands for it, or an address of its own,
/// which a socket can be bound to.
fn this_machine(ip: IpAddr) -> bool {
    let ip = ip.to_canonical();
    ip.is_loopback() || ip.is_unspecified() || std::net::UdpSocket::bind(SocketAddr::new(ip, 0)).is_ok()
}

/// A connection to `host:port` from here, to the addresses its name was found at, never to this machine; the SOCKS5
/// reply for the browser when there is none.
async fn from_here(host: &str, port: u16) -> Result<TcpStream, u8> {
    let found: Vec<SocketAddr> = match tokio::time::timeout(CONNECT, tokio::net::lookup_host((host, port))).await {
        Ok(Ok(found)) => found.collect(),
        Ok(Err(_)) => return Err(UNREACHABLE),
        Err(_) => return Err(TIMED_OUT),
    };
    if found.is_empty() {
        return Err(UNREACHABLE);
    }
    // A name that answers with this machine among other addresses could be steered to it.
    if found.iter().any(|a| this_machine(a.ip())) {
        return Err(NOT_ALLOWED);
    }
    match tokio::time::timeout(CONNECT, TcpStream::connect(found.as_slice())).await {
        Ok(Ok(up)) => Ok(up),
        Ok(Err(e)) => Err(match e.kind() {
            std::io::ErrorKind::ConnectionRefused => REFUSED,
            std::io::ErrorKind::TimedOut => TIMED_OUT,
            _ => UNREACHABLE,
        }),
        Err(_) => Err(TIMED_OUT),
    }
}

/// Serves one browser connection; `reset` makes closing `client` a reset when the connection broke on the way.
async fn carry<C: AsyncRead + AsyncWrite + Unpin>(mut client: C, ask: &Ask, reset: fn(&C)) {
    let Ok(Ok(Some((host, port)))) = tokio::time::timeout(HANDSHAKE, greet(&mut client)).await else { return };
    let mut up: Box<dyn Pipe> = match ask(host.clone(), port).await {
        Way::Through(up) => up,
        Way::Failed(code) => {
            let _ = client.write_all(&reply(code)).await;
            return;
        }
        Way::Here => match from_here(&host, port).await {
            Ok(up) => Box::new(up),
            Err(code) => {
                let _ = client.write_all(&reply(code)).await;
                return;
            }
        },
    };
    if client.write_all(&reply(OK)).await.is_ok() && tokio::io::copy_bidirectional(&mut client, &mut up).await.is_err() {
        reset(&client);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Connects through the proxy on `door_port` to `host:port`, sends `hello` and returns the reply code and what came
    /// back (five bytes when the code is [`OK`]).
    async fn hello(door_port: u16, host: &str, port: u16) -> (u8, Vec<u8>) {
        let mut s = TcpStream::connect(("127.0.0.1", door_port)).await.unwrap();
        s.write_all(&[5, 1, 0]).await.unwrap();
        let mut greeting = [0u8; 2];
        s.read_exact(&mut greeting).await.unwrap();
        assert_eq!(greeting, [5, 0]);
        let mut ask = vec![5, 1, 0, 3, host.len() as u8];
        ask.extend_from_slice(host.as_bytes());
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

    /// A server on this machine that answers five bytes with them in capitals.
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

    fn ask(way: impl Fn() -> Way + Send + Sync + 'static) -> Ask {
        let way = Arc::new(way);
        Arc::new(move |_, _| {
            let way = way.clone();
            Box::pin(async move { way() })
        })
    }

    #[tokio::test]
    async fn here_never_reaches_this_machine() {
        let port = echo_upper().await;
        let door = Door::open(ask(|| Way::Here)).await.unwrap();
        for host in ["localhost", "127.0.0.1", "0.0.0.0", "::1"] {
            assert_eq!(hello(door.port, host, port).await, (NOT_ALLOWED, vec![]), "{host}");
        }
        assert_eq!(hello(door.port, "nowhere.invalid", port).await, (UNREACHABLE, vec![]));
    }

    #[test]
    fn this_machine_is_its_loopback_and_its_own_addresses_and_no_other() {
        for text in ["127.0.0.1", "127.3.2.1", "::1", "::ffff:127.0.0.1", "0.0.0.0", "::"] {
            assert!(this_machine(text.parse().unwrap()), "{text}");
        }
        assert!(!this_machine("8.8.8.8".parse().unwrap()));
        assert!(!this_machine("2606:4700::1111".parse().unwrap()));
    }

    /// A way through that breaks as soon as it is read.
    struct Broken;

    impl AsyncRead for Broken {
        fn poll_read(self: Pin<&mut Self>, _: &mut std::task::Context<'_>, _: &mut tokio::io::ReadBuf<'_>) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Ready(Err(std::io::ErrorKind::ConnectionReset.into()))
        }
    }

    impl AsyncWrite for Broken {
        fn poll_write(self: Pin<&mut Self>, _: &mut std::task::Context<'_>, buf: &[u8]) -> std::task::Poll<std::io::Result<usize>> {
            std::task::Poll::Ready(Ok(buf.len()))
        }
        fn poll_flush(self: Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Ready(Ok(()))
        }
        fn poll_shutdown(self: Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Ready(Ok(()))
        }
    }

    #[tokio::test]
    async fn a_way_through_that_breaks_resets_the_browsers_connection() {
        let door = Door::open(ask(|| Way::Through(Box::new(Broken)))).await.unwrap();
        let mut s = TcpStream::connect(("127.0.0.1", door.port)).await.unwrap();
        s.write_all(&[5, 1, 0]).await.unwrap();
        let mut greeting = [0u8; 2];
        s.read_exact(&mut greeting).await.unwrap();
        let mut asked = vec![5, 1, 0, 3, 11];
        asked.extend_from_slice(b"example.com");
        asked.extend_from_slice(&443u16.to_be_bytes());
        s.write_all(&asked).await.unwrap();
        let mut answer = [0u8; 10];
        s.read_exact(&mut answer).await.unwrap();
        assert_eq!(answer[1], OK);
        let mut rest = Vec::new();
        let read = s.read_to_end(&mut rest).await;
        assert_eq!(read.map_err(|e| e.kind()), Err(std::io::ErrorKind::ConnectionReset), "a break is not an end");
    }

    #[tokio::test]
    async fn through_carries_the_bytes_on_the_pipe_it_was_given() {
        let door = Door::open(Arc::new(|host, port| {
            Box::pin(async move {
                assert_eq!((host.as_str(), port), ("example.com", 443));
                let (near, mut far) = tokio::io::duplex(64);
                tokio::spawn(async move {
                    let mut buf = [0u8; 5];
                    far.read_exact(&mut buf).await.unwrap();
                    far.write_all(b"OWNER").await.unwrap();
                });
                Way::Through(Box::new(near))
            })
        }))
        .await
        .unwrap();
        assert_eq!(hello(door.port, "example.com", 443).await, (OK, b"OWNER".to_vec()));
    }

    #[tokio::test]
    async fn an_exit_that_failed_answers_the_browser() {
        let door = Door::open(ask(|| Way::Failed(TIMED_OUT))).await.unwrap();
        assert_eq!(hello(door.port, "example.com", 443).await, (TIMED_OUT, vec![]));
    }

    #[tokio::test]
    async fn a_unix_door_serves_whoever_has_its_socket() {
        let port = echo_upper().await;
        let dir = std::env::temp_dir().join(format!("socks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sock");
        let to_echo: Ask = Arc::new(move |_, _| Box::pin(async move { Way::Through(Box::new(TcpStream::connect(("127.0.0.1", port)).await.unwrap())) }));
        let _door = Door::open_unix(&path, to_echo).unwrap();
        // As the computer's socat does: the browser's bytes, unchanged, on the socket.
        let mut s = tokio::net::UnixStream::connect(&path).await.unwrap();
        s.write_all(&[5, 1, 0]).await.unwrap();
        let mut greeting = [0u8; 2];
        s.read_exact(&mut greeting).await.unwrap();
        let mut asked = vec![5, 1, 0, 1, 127, 0, 0, 1];
        asked.extend_from_slice(&port.to_be_bytes());
        s.write_all(&asked).await.unwrap();
        let mut answer = [0u8; 10];
        s.read_exact(&mut answer).await.unwrap();
        assert_eq!(answer[1], OK);
        s.write_all(b"hello").await.unwrap();
        let mut back = [0u8; 5];
        s.read_exact(&mut back).await.unwrap();
        assert_eq!(&back, b"HELLO");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_an_exit_that_tried_ends_the_connection() {
        assert!(matches!(Way::of(Err(Code::Unavailable)), Way::Here));
        assert!(matches!(Way::of(Err(Code::Refused)), Way::Here));
        assert!(matches!(Way::of(Err(Code::Timeout)), Way::Failed(TIMED_OUT)));
        assert!(matches!(Way::of(Err(Code::Failed)), Way::Failed(REFUSED)));
    }
}
