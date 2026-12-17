//! The events connection: one reader thread turns daemon events into [`ChannelEvent`]s.
//!
//! `peer.*`, `pair.*`, `config.changed` and `events.dropped` are always subscribed
//! ([`EVENT_TYPES`]); with `app.messages` also [`APP_EVENT_TYPES`] (see `open.rs`). The daemon
//! acknowledges a message itself once it handed it to this subscription, and drops duplicate
//! ids, so nothing is acknowledged here.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use lapis_p2p::daemon::{DaemonInput, Event};
use serde_json::Value;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

use super::{channel_error, DaemonChannel};
use crate::channel::{ChannelError, ChannelEvent, Incoming, PeerId};

/// The event types the opener must subscribe to.
///
/// `config.changed` is there because today's daemon has no `peer.added`, `peer.removed` or
/// `peer.updated`: a role or peer-list change shows up as a config change.
pub const EVENT_TYPES: [&str; 4] = ["peer.*", "pair.*", "config.changed", "events.dropped"];

/// The further types for a daemon with app messages.
pub const APP_EVENT_TYPES: [&str; 4] =
    ["app.message", "app.delivered", "app.expired", "app.denied"];

/// An `app.*` event; `None` when a member is missing or malformed.
fn app_event(kind: &str, data: &Value) -> Option<ChannelEvent> {
    let text = |name: &str| data.get(name).and_then(Value::as_str).map(str::to_owned);
    let device_id = PeerId::parse(&text("deviceId")?)?;
    let topic = text("topic")?;
    Some(match kind {
        "app.message" => ChannelEvent::Message(Incoming {
            id: text("id")?,
            device_id,
            topic,
            data: data.get("data")?.clone(),
            // The daemon sends `receivedAt` as text and nothing reads the time.
            received_at_ms: 0,
        }),
        "app.delivered" => ChannelEvent::Delivered {
            id: text("id")?,
            device_id,
            topic,
        },
        "app.expired" => ChannelEvent::Expired {
            id: text("id")?,
            device_id,
            topic,
            reason: text("reason").unwrap_or_default(),
        },
        "app.denied" => ChannelEvent::Denied { device_id, topic },
        _ => return None,
    })
}

/// What one daemon event means to the service.
#[derive(Debug, PartialEq)]
pub enum Mapped {
    Channel(ChannelEvent),
    /// `pair.succeeded`: remembered for `pair_accept`, and forwarded as
    /// [`ChannelEvent::Paired`].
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
        // The peer list or a role changed (v0.2.0 has the `peer.*` events; today's daemon only
        // says `config.changed`), or events were dropped: the state must be re-read.
        "peer.added" | "peer.removed" | "peer.updated" | "peer.introduced"
        | "peer.unintroduced" | "config.changed" | "events.dropped" => {
            channel(ChannelEvent::PeersChanged)
        }
        kind if kind.starts_with("app.") => {
            app_event(kind, &event.data).map_or(Mapped::Ignored, channel)
        }
        "pair.succeeded" => device(event).map_or(Mapped::Ignored, Mapped::Paired),
        _ => Mapped::Ignored,
    }
}

/// How often an idle reader thread checks that its consumer is still there.
const POLL: Duration = Duration::from_millis(100);

fn bridge(
    channel: DaemonChannel,
    link: u64,
    events: Receiver<DaemonInput>,
    out: UnboundedSender<ChannelEvent>,
) {
    loop {
        match events.recv_timeout(POLL) {
            Ok(DaemonInput::Event(event)) => match map_event(&event) {
                Mapped::Channel(e) => {
                    if out.send(e).is_err() {
                        break;
                    }
                }
                Mapped::Paired(peer) => {
                    channel.remember_pair(peer.clone());
                    if out.send(ChannelEvent::Paired(peer)).is_err() {
                        break;
                    }
                }
                Mapped::Ignored => {}
            },
            Ok(DaemonInput::Lost) | Err(RecvTimeoutError::Disconnected) => {
                // Lost, or the daemon side went away without saying so: the stream ends once.
                // Forget the link first: whoever sees `Lost` reconnects at once.
                channel.drop_link(link);
                let _ = out.send(ChannelEvent::Lost);
                return;
            }
            // Nobody listens any more (the service stopped): close at once, so the event
            // connection does not outlive its user until the daemon's next event.
            Err(RecvTimeoutError::Timeout) if out.is_closed() => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
    // The event connection goes first, then the link that holds the rest of it.
    drop(events);
    channel.drop_link(link);
}

impl DaemonChannel {
    /// A stream of peer and app events. A second subscription opens a new connection.
    /// `topics` is not used: the daemon subscription is made when the connection is opened,
    /// filtered to the friends topic (`open.rs`), and the service checks the topic again.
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
