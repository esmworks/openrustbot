//! A data channel as a byte stream, so a TCP connection can be piped through it unchanged.

use bytes::BytesMut;
use std::sync::Arc;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, DuplexStream, WriteHalf};
use tokio::sync::watch;
use webrtc::data_channel::{DataChannel, DataChannelEvent};

/// The largest message sent at once: what the other end reads in one piece.
pub const CHUNK: usize = 16 * 1024;
/// What each direction holds in memory between the channel and the stream's reader.
const WINDOW: usize = 256 * 1024;

/// Waits until `channel` is open. False when it closed first.
pub async fn opened(channel: &Arc<dyn DataChannel>) -> bool {
    while let Some(event) = channel.poll().await {
        match event {
            DataChannelEvent::OnOpen => return true,
            DataChannelEvent::OnClose => return false,
            _ => {}
        }
    }
    false
}

/// The channel as a byte stream: what is written goes out in [`CHUNK`]-sized messages, and what arrives is read. Each
/// direction ends on its own, as TCP's do: when the stream's writer shuts down, an empty message tells the other end,
/// whose reader then ends while its writer goes on; the channel closes once both directions have ended, or the other
/// end closes it. The channel must be open already, or `pending` must hold the messages that came with it.
pub fn stream(channel: Arc<dyn DataChannel>, pending: Vec<BytesMut>) -> DuplexStream {
    let (ours, theirs) = tokio::io::duplex(WINDOW);
    let (mut read_half, mut write_half) = tokio::io::split(ours);
    let inbound = channel.clone();
    let (read_done, mut reading_ended) = watch::channel(false);
    let reader = tokio::spawn(async move {
        read_into(&inbound, pending, &mut write_half).await;
        let _ = write_half.shutdown().await;
        read_done.send_replace(true);
    });
    tokio::spawn(async move {
        let mut buf = vec![0u8; CHUNK];
        let mut ended_here = true;
        loop {
            match read_half.read(&mut buf).await {
                Ok(0) => break,
                Err(_) => {
                    ended_here = false;
                    break;
                }
                Ok(n) => {
                    let Some(chunk) = buf.get(..n) else { break };
                    if channel.send(BytesMut::from(chunk)).await.is_err() {
                        ended_here = false;
                        break;
                    }
                }
            }
        }
        // An empty message is no data to an end that does not know it as the end, so either end may be older.
        if ended_here && channel.send(BytesMut::new()).await.is_ok() {
            let _ = reading_ended.wait_for(|done| *done).await;
        }
        // Closing resets the channel's stream, which drops what SCTP has not sent yet: the end of a response would be
        // lost. So the channel closes once the other end has everything, or after a while if it never takes it.
        let drained = async {
            while channel.outstanding_bytes().await.is_ok_and(|n| n > 0) {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        };
        let _ = tokio::time::timeout(std::time::Duration::from_secs(30), drained).await;
        let _ = channel.close().await;
        reader.abort();
    });
    theirs
}

/// Writes what arrives on `channel` until the other end's writer ended (its empty message), the channel closed, or
/// this side's reader went away.
async fn read_into(channel: &Arc<dyn DataChannel>, pending: Vec<BytesMut>, out: &mut WriteHalf<DuplexStream>) {
    for data in pending {
        if data.is_empty() || out.write_all(&data).await.is_err() {
            return;
        }
    }
    while let Some(event) = channel.poll().await {
        match event {
            DataChannelEvent::OnMessage(message) => {
                if message.data.is_empty() || out.write_all(&message.data).await.is_err() {
                    return;
                }
            }
            DataChannelEvent::OnClose => return,
            _ => {}
        }
    }
}
