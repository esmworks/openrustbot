//! One WebRTC connection, with what it gathers and receives as channels a caller can wait on.

use crate::signal::{IceCandidate, IceServer};
use anyhow::Context as _;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use webrtc::data_channel::DataChannel;
use webrtc::peer_connection::{
    PeerConnection, PeerConnectionBuilder, PeerConnectionEventHandler, RTCConfigurationBuilder, RTCIceCandidateInit, RTCIceGatheringState,
    RTCIceServer, RTCPeerConnectionIceEvent, RTCPeerConnectionState, RTCSessionDescription, SettingEngineBuilder,
};

/// What one channel may hold unsent before `send` waits: a slow other end slows the sender down instead of the
/// sender's memory growing with the file.
const SEND_BUFFER: usize = 1024 * 1024;

/// Where the connection gathers its own candidates. Any address of either family by default, so a network with IPv6
/// alone still has candidates; an address that cannot be bound is skipped. Tests use the loopback alone.
#[derive(Clone, Debug)]
pub struct Options {
    pub udp: Vec<String>,
    /// How long the connection may hear nothing before it counts as disconnected, then how much longer before it
    /// counts as failed and ends. `None` keeps the library's own, 5 s and 25 s more.
    pub gives_up: Option<(Duration, Duration)>,
}

impl Default for Options {
    fn default() -> Self {
        Options { udp: vec!["0.0.0.0:0".into(), "[::]:0".into()], gives_up: None }
    }
}

pub struct Peer {
    pub pc: Arc<dyn PeerConnection>,
    /// This side's candidates, for the other side; `None` once gathering is complete.
    pub candidates: mpsc::UnboundedReceiver<Option<IceCandidate>>,
    /// Channels the other side opened.
    pub channels: mpsc::UnboundedReceiver<Arc<dyn DataChannel>>,
    pub state: watch::Receiver<RTCPeerConnectionState>,
}

struct Events {
    candidates: mpsc::UnboundedSender<Option<IceCandidate>>,
    channels: mpsc::UnboundedSender<Arc<dyn DataChannel>>,
    state: watch::Sender<RTCPeerConnectionState>,
}

#[async_trait::async_trait]
impl PeerConnectionEventHandler for Events {
    async fn on_ice_candidate(&self, event: RTCPeerConnectionIceEvent) {
        if let Ok(init) = event.candidate.to_json() {
            let _ = self.candidates.send(Some(IceCandidate {
                candidate: init.candidate,
                sdp_mid: init.sdp_mid,
                sdp_m_line_index: init.sdp_mline_index,
                username_fragment: init.username_fragment,
            }));
        }
    }

    async fn on_ice_gathering_state_change(&self, state: RTCIceGatheringState) {
        if state == RTCIceGatheringState::Complete {
            let _ = self.candidates.send(None);
        }
    }

    async fn on_connection_state_change(&self, state: RTCPeerConnectionState) {
        let _ = self.state.send(state);
    }

    async fn on_data_channel(&self, channel: Arc<dyn DataChannel>) {
        let _ = self.channels.send(channel);
    }
}

impl Peer {
    pub async fn new(ice: &[IceServer], options: &Options) -> anyhow::Result<Peer> {
        let servers = ice
            .iter()
            .map(|s| RTCIceServer {
                urls: s.urls.clone(),
                username: s.username.clone().unwrap_or_default(),
                credential: s.credential.clone().unwrap_or_default(),
            })
            .collect();
        let (candidates_tx, candidates) = mpsc::unbounded_channel();
        let (channels_tx, channels) = mpsc::unbounded_channel();
        let (state_tx, state) = watch::channel(RTCPeerConnectionState::New);
        let mut builder = PeerConnectionBuilder::new();
        if let Some((disconnected, failed)) = options.gives_up {
            builder = builder.with_setting_engine(SettingEngineBuilder::new().with_ice_timeouts(Some(disconnected), Some(failed), None).build());
        }
        let pc = builder
            .with_configuration(RTCConfigurationBuilder::new().with_ice_servers(servers).build())
            .with_handler(Arc::new(Events { candidates: candidates_tx, channels: channels_tx, state: state_tx }))
            .with_udp_addrs(options.udp.clone())
            .with_data_channel_send_buffer_limit(SEND_BUFFER)
            .build()
            .await
            .context("making the WebRTC connection")?;
        Ok(Peer { pc: Arc::new(pc), candidates, channels, state })
    }

    /// Makes the offer and takes it as this side's description.
    pub async fn offer(&self) -> anyhow::Result<String> {
        let offer = self.pc.create_offer(None).await?;
        self.pc.set_local_description(offer).await?;
        Ok(self.pc.local_description().await.context("no local description")?.sdp)
    }

    /// Takes the other side's offer and answers it.
    pub async fn answer(&self, offer: String) -> anyhow::Result<String> {
        self.pc.set_remote_description(RTCSessionDescription::offer(offer)?).await?;
        let answer = self.pc.create_answer(None).await?;
        self.pc.set_local_description(answer).await?;
        Ok(self.pc.local_description().await.context("no local description")?.sdp)
    }

    pub async fn accept(&self, answer: String) -> anyhow::Result<()> {
        self.pc.set_remote_description(RTCSessionDescription::answer(answer)?).await?;
        Ok(())
    }

    /// Adds the other side's candidate; `None`, its end of candidates, needs nothing.
    pub async fn add_candidate(&self, candidate: Option<IceCandidate>) -> anyhow::Result<()> {
        let Some(c) = candidate else { return Ok(()) };
        self.pc
            .add_ice_candidate(RTCIceCandidateInit {
                candidate: c.candidate,
                sdp_mid: c.sdp_mid,
                sdp_mline_index: c.sdp_m_line_index,
                username_fragment: c.username_fragment,
                ..Default::default()
            })
            .await?;
        Ok(())
    }

    /// The DTLS fingerprints of this side and of the other, normalized; known once both descriptions are set.
    pub async fn fingerprints(&self) -> Option<(String, String)> {
        let local = crate::proof::sdp_fingerprint(&self.pc.local_description().await?.sdp)?;
        let remote = crate::proof::sdp_fingerprint(&self.pc.remote_description().await?.sdp)?;
        Some((local, remote))
    }

}

/// Waits until the connection has failed or closed.
pub async fn ended(state: &mut watch::Receiver<RTCPeerConnectionState>) {
    loop {
        if matches!(*state.borrow(), RTCPeerConnectionState::Failed | RTCPeerConnectionState::Closed) {
            return;
        }
        if state.changed().await.is_err() {
            return;
        }
    }
}
