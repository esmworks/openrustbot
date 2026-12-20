use super::*;
use std::sync::atomic::AtomicU64;
use tokio::net::TcpListener;

/// Two muxes wired back to back, as over one channel; `sent` counts the data bytes the exit put on it.
fn pair(dial: Option<Dial>) -> (Mux, Mux, Arc<AtomicU64>) {
    let (entry, mut to_exit) = Mux::new(None);
    let (exit, mut to_entry) = Mux::new(dial);
    let sent = Arc::new(AtomicU64::new(0));
    let (e, x, counted) = (entry.clone(), exit.clone(), sent.clone());
    tokio::spawn(async move {
        while let Some(f) = to_exit.recv().await {
            x.receive(&f);
        }
    });
    tokio::spawn(async move {
        while let Some(f) = to_entry.recv().await {
            if f.first() == Some(&DATA) {
                counted.fetch_add((f.len() - HEADER) as u64, Ordering::Relaxed);
            }
            e.receive(&f);
        }
    });
    (entry, exit, sent)
}

/// An exit that connects every open to `port` on this machine, whatever was asked for.
fn to_port(port: u16) -> Dial {
    Arc::new(move |_host, _port| Box::pin(async move { TcpStream::connect(("127.0.0.1", port)).await.map_err(|_| Code::Failed) }))
}

async fn listen() -> (TcpListener, u16) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    (l, port)
}

#[tokio::test]
async fn a_stream_carries_both_directions_and_ends_cleanly() {
    let (l, port) = listen().await;
    tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        let mut asked = Vec::new();
        s.read_to_end(&mut asked).await.unwrap();
        s.write_all(&asked.to_ascii_uppercase()).await.unwrap();
    });
    let (entry, _exit, _) = pair(Some(to_port(port)));
    let mut s = entry.open("example.com", 443).await.unwrap();
    s.write_all(b"hello").await.unwrap();
    s.shutdown().await.unwrap();
    let mut back = String::new();
    s.read_to_string(&mut back).await.unwrap();
    assert_eq!(back, "HELLO");
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(lock(&entry.0.streams).is_empty(), "the stream is let go once both ends finished");
}

#[tokio::test]
async fn an_open_says_why_it_failed_and_an_entry_without_an_exit_is_unavailable() {
    let refuse: Dial = Arc::new(|_, _| Box::pin(async { Err(Code::Refused) }));
    let (entry, _exit, _) = pair(Some(refuse));
    assert_eq!(entry.open("10.0.0.1", 443).await.err(), Some(Code::Refused));
    let (entry, _exit, _) = pair(None);
    assert_eq!(entry.open("example.com", 443).await.err(), Some(Code::Unavailable));
}

#[tokio::test]
async fn every_stream_ends_when_the_channel_goes_away() {
    let (l, port) = listen().await;
    tokio::spawn(async move {
        let (_s, _) = l.accept().await.unwrap();
        tokio::time::sleep(Duration::from_secs(30)).await;
    });
    let (entry, exit, _) = pair(Some(to_port(port)));
    let mut s = entry.open("example.com", 443).await.unwrap();
    entry.close();
    exit.close();
    let mut rest = Vec::new();
    let ended = tokio::time::timeout(Duration::from_secs(2), s.read_to_end(&mut rest)).await;
    assert!(ended.is_ok(), "the reader is not left waiting");
    assert_eq!(entry.open("example.com", 443).await.err(), Some(Code::Unavailable));
}

#[tokio::test]
async fn a_large_transfer_arrives_whole_and_a_slow_reader_holds_the_far_writer_back() {
    const TOTAL: usize = 4 << 20;
    let (l, port) = listen().await;
    tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        let block: Vec<u8> = (0..TOTAL).map(|i| (i % 251) as u8).collect();
        let _ = s.write_all(&block).await;
    });
    let (entry, _exit, sent) = pair(Some(to_port(port)));
    let mut s = entry.open("example.com", 443).await.unwrap();
    // Nobody reads for a while: the exit stops at its window instead of sending the whole of it.
    tokio::time::sleep(Duration::from_millis(400)).await;
    let early = sent.load(Ordering::Relaxed) as usize;
    assert!(early <= WINDOW + 2 * MAX_CHUNK, "{early} bytes went out before anyone read");
    let mut got = Vec::new();
    s.read_to_end(&mut got).await.unwrap();
    assert_eq!(got.len(), TOTAL);
    assert!(got.iter().enumerate().all(|(i, b)| *b == (i % 251) as u8), "the bytes arrive in order");
}

#[tokio::test]
async fn an_open_given_up_ends_at_the_exit_too() {
    let (l, port) = listen().await;
    let slow: Dial = Arc::new(move |_, _| {
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            TcpStream::connect(("127.0.0.1", port)).await.map_err(|_| Code::Failed)
        })
    });
    let (entry, exit, _) = pair(Some(slow));
    let gave_up = tokio::time::timeout(Duration::from_millis(50), entry.open("example.com", 443)).await;
    assert!(gave_up.is_err());
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(lock(&exit.0.streams).is_empty(), "the exit dropped what it connected for nobody");
    drop(l);
}

#[tokio::test(start_paused = true)]
async fn an_exit_that_never_answers_is_unavailable_so_the_caller_can_go_another_way() {
    // The frames go nowhere: the far end is a computer that went to sleep without closing anything.
    let (entry, _frames) = Mux::new(None);
    assert_eq!(entry.open("example.com", 443).await.err(), Some(Code::Unavailable));
}

#[tokio::test]
async fn a_stream_that_breaks_reads_as_a_break_not_an_end() {
    let (l, port) = listen().await;
    tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        s.write_all(b"part of it").await.unwrap();
        tokio::time::sleep(Duration::from_secs(30)).await;
    });
    let (entry, exit, _) = pair(Some(to_port(port)));
    let mut s = entry.open("example.com", 443).await.unwrap();
    let mut first = [0u8; 10];
    s.read_exact(&mut first).await.unwrap();
    // The exit's connection breaks: it resets the stream, and the entry's reader is told so.
    exit.reset(1);
    let mut rest = Vec::new();
    let read = tokio::time::timeout(Duration::from_secs(2), s.read_to_end(&mut rest)).await.unwrap();
    assert_eq!(read.map_err(|e| e.kind()), Err(std::io::ErrorKind::ConnectionReset));
    assert!(s.write_all(b"more").await.is_err());

    // So does one whose channel went away.
    let mut s = entry.open("example.com", 443).await.unwrap();
    entry.close();
    let read = tokio::time::timeout(Duration::from_secs(2), s.read_to_end(&mut rest)).await.unwrap();
    assert_eq!(read.map_err(|e| e.kind()), Err(std::io::ErrorKind::ConnectionReset));
}

#[tokio::test]
async fn a_stream_let_go_of_while_open_ends_at_the_exit_and_its_site() {
    let (l, port) = listen().await;
    let (closed, site) = oneshot::channel();
    tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        // A site that sends nothing until asked, as an idle WebSocket does.
        let mut buf = [0u8; 16];
        let _ = closed.send(s.read(&mut buf).await.map(|n| n == 0).unwrap_or(true));
    });
    let (entry, exit, _) = pair(Some(to_port(port)));
    let s = entry.open("example.com", 443).await.unwrap();
    drop(s);
    let ended = tokio::time::timeout(Duration::from_secs(2), site).await.unwrap().unwrap();
    assert!(ended, "the site's connection is closed, not left half open");
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(lock(&entry.0.streams).is_empty() && lock(&exit.0.streams).is_empty(), "both ends let the stream go");
}
