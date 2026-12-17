//! The events connection: one reader thread turns daemon events into [`ChannelEvent`]s.
//!
//! Only `peer.*`, `pair.*` and `events.dropped` are subscribed (see [`EVENT_TYPES`]); app
//! events are added with the real app channel.

use std::sync::mpsc::Receiver;
use std::thread;

use lapis_p2p::daemon::{DaemonInput, Event};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

use super::{channel_error, DaemonChannel};
use crate::channel::{ChannelError, ChannelEvent, PeerId};

/// The event types the opener must subscribe to.
pub const EVENT_TYPES: [&str; 3] = ["peer.*", "pair.*", "events.dropped"];

/// What one daemon event means to the service.
#[derive(Debug, PartialEq)]
pub enum Mapped {
    Channel(ChannelEvent),
    /// `pair.succeeded`: remembered for `pair_accept`, not forwarded.
    Paired(PeerId),
    Ignored,
}

fn device(event: &Event) -> Option<PeerId> {
    PeerId::parse(&event.peer()?.device_id)
}

/// Maps one daemon event; anything unknown or malformed is [`Mapped::Ignored`].
pub fn map_event(event: &Event) -> Mapped {
    let channel = |e| Mapped::Channel(e);
    match event.kind.as_str() {
        "peer.connected" => {
            device(event).map_or(Mapped::Ignored, |d| channel(ChannelEvent::PeerOnline(d)))
        }
        "peer.disconnected" => {
            device(event).map_or(Mapped::Ignored, |d| channel(ChannelEvent::PeerOffline(d)))
        }
        // The peer list or a role changed; events were dropped, so the state must be re-read.
        "peer.added" | "peer.removed" | "peer.updated" | "peer.introduced"
        | "peer.unintroduced" | "events.dropped" => channel(ChannelEvent::PeersChanged),
        "pair.succeeded" => device(event).map_or(Mapped::Ignored, Mapped::Paired),
        _ => Mapped::Ignored,
    }
}

fn bridge(
    channel: DaemonChannel,
    link: u64,
    events: Receiver<DaemonInput>,
    out: UnboundedSender<ChannelEvent>,
) {
    for input in events {
        match input {
            DaemonInput::Event(event) => match map_event(&event) {
                Mapped::Channel(e) => {
                    if out.send(e).is_err() {
                        return;
                    }
                }
                Mapped::Paired(peer) => channel.remember_pair(peer),
                Mapped::Ignored => {}
            },
            DaemonInput::Lost => break,
        }
    }
    // Lost, or the daemon side went away without saying so: either way the stream ends once.
    channel.drop_link(link);
    let _ = out.send(ChannelEvent::Lost);
}

impl DaemonChannel {
    /// A stream of peer events. A second subscription opens a new connection. `topics` is not
    /// used: there are no app events yet.
    pub(super) async fn subscribe_events(
        &self,
        _topics: &[String],
    ) -> Result<UnboundedReceiver<ChannelEvent>, ChannelError> {
        let (link, events) = self.take_events().await.map_err(channel_error)?;
        let (tx, rx) = unbounded_channel();
        let me = self.clone();
        thread::Builder::new()
            .name("friends-daemon-events".to_owned())
            .spawn(move || bridge(me, link, events, tx))
            .map_err(|_| ChannelError::Unavailable)?;
        Ok(rx)
    }
}
