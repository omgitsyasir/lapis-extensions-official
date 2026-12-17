//! [`DaemonChannel`]: the real [`AppChannel`] and [`Pairing`] over `lapis_p2p::daemon`.
//!
//! Today's daemon gives the real local id, capability probe, peers with roles and online state,
//! peer events, reconnect and pairing. App messages (`v1.app.*`) are not shipped, so
//! `set_topic`, `remove_topic`, `send`, `queued_ids` and `cancel_queued` are gated stubs (see
//! `app.rs`).
//!
//! The daemon client is blocking (`std` threads and channels), so every call runs on
//! `spawn_blocking` and the event connection is bridged by one reader thread. The connection
//! is opened lazily through an [`Opener`] and again after it was lost.

mod app;
mod events;
mod features;
mod forget;
mod pairing;
mod peers;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, MutexGuard};

pub use events::EVENT_TYPES;
use lapis_p2p::daemon::{Daemon, DaemonInput, RpcError};
use serde_json::Value;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::channel::{
    AppChannel, ChannelError, ChannelEvent, Features, PeerId, PeerInfo, RemoveError, RoleSnapshot,
    SendError, SendMode, Sent, TopicSpec,
};

/// How many recent `pair.succeeded` device ids are remembered for the accept fallback.
const RECENT_PAIRS: usize = 16;

/// One opened daemon: the request client, its event connection and the daemon's own id.
pub struct Opened {
    pub daemon: Arc<dyn Daemon + Send + Sync>,
    pub events: Receiver<DaemonInput>,
    pub local_id: String,
}

/// Opens the daemon (called again after the connection was lost). Blocking; it runs on a
/// blocking thread.
pub type Opener = Box<dyn Fn() -> Result<Opened, RpcError> + Send + Sync>;

struct Conn {
    id: u64,
    daemon: Arc<dyn Daemon + Send + Sync>,
    local_id: PeerId,
    events: Option<Receiver<DaemonInput>>,
    /// The capability probe of this connection, once made.
    app: Option<bool>,
}

/// What a call needs from the current connection.
#[derive(Clone)]
pub(crate) struct Link {
    pub id: u64,
    pub daemon: Arc<dyn Daemon + Send + Sync>,
    pub local_id: PeerId,
}

pub(crate) struct Inner {
    opener: Opener,
    current: Mutex<Option<Conn>>,
    /// Serialises opens so two callers never open twice.
    opening: tokio::sync::Mutex<()>,
    next_id: AtomicU64,
    pairs: Mutex<VecDeque<PeerId>>,
}

#[derive(Clone)]
pub struct DaemonChannel {
    pub(crate) inner: Arc<Inner>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl DaemonChannel {
    pub fn new(opener: Opener) -> Self {
        Self {
            inner: Arc::new(Inner {
                opener,
                current: Mutex::new(None),
                opening: tokio::sync::Mutex::new(()),
                next_id: AtomicU64::new(1),
                pairs: Mutex::new(VecDeque::new()),
            }),
        }
    }

    fn link_now(&self) -> Option<Link> {
        lock(&self.inner.current).as_ref().map(|c| Link {
            id: c.id,
            daemon: c.daemon.clone(),
            local_id: c.local_id.clone(),
        })
    }

    /// The current connection, opened first when there is none.
    pub(crate) async fn link(&self) -> Result<Link, RpcError> {
        if let Some(link) = self.link_now() {
            return Ok(link);
        }
        let _opening = self.inner.opening.lock().await;
        if let Some(link) = self.link_now() {
            return Ok(link);
        }
        let inner = self.inner.clone();
        let opened = tokio::task::spawn_blocking(move || (inner.opener)())
            .await
            .map_err(|_| RpcError::Unavailable("the daemon open task failed".to_owned()))??;
        self.install(opened)
    }

    fn install(&self, opened: Opened) -> Result<Link, RpcError> {
        let local_id = PeerId::parse(&opened.local_id).ok_or(RpcError::Rpc {
            code: -32603,
            message: "the daemon reported an invalid device id".to_owned(),
        })?;
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let link = Link {
            id,
            daemon: opened.daemon.clone(),
            local_id: local_id.clone(),
        };
        *lock(&self.inner.current) = Some(Conn {
            id,
            daemon: opened.daemon,
            local_id,
            events: Some(opened.events),
            app: None,
        });
        Ok(link)
    }

    /// Forgets connection `id` (only that one: a newer connection stays).
    pub(crate) fn drop_link(&self, id: u64) {
        let mut current = lock(&self.inner.current);
        if current.as_ref().is_some_and(|c| c.id == id) {
            *current = None;
        }
    }

    /// One daemon call on a blocking thread. A lost connection is forgotten so the next call
    /// opens it again.
    pub(crate) async fn call(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        let link = self.link().await?;
        let method = method.to_owned();
        let daemon = link.daemon.clone();
        let result = tokio::task::spawn_blocking(move || daemon.call(&method, params))
            .await
            .map_err(|_| RpcError::Unavailable("the daemon call task failed".to_owned()))?;
        if matches!(result, Err(RpcError::Unavailable(_))) {
            self.drop_link(link.id);
        }
        result
    }

    /// The events of the current connection, or of a new one when they are already taken.
    pub(crate) async fn take_events(&self) -> Result<(u64, Receiver<DaemonInput>), RpcError> {
        for _ in 0..2 {
            let link = self.link().await?;
            let mut current = lock(&self.inner.current);
            if let Some(conn) = current.as_mut().filter(|c| c.id == link.id) {
                if let Some(events) = conn.events.take() {
                    return Ok((conn.id, events));
                }
                *current = None;
            }
        }
        Err(RpcError::Unavailable("no event connection".to_owned()))
    }

    pub(crate) fn remember_pair(&self, peer: PeerId) {
        let mut pairs = lock(&self.inner.pairs);
        if pairs.len() >= RECENT_PAIRS {
            pairs.pop_front();
        }
        pairs.push_back(peer);
    }

    pub(crate) fn recent_pairs(&self) -> Vec<PeerId> {
        lock(&self.inner.pairs).iter().cloned().collect()
    }

    /// A removed peer is not a recent pairing any more.
    pub(crate) fn forget_pair(&self, peer: &PeerId) {
        lock(&self.inner.pairs).retain(|p| p != peer);
    }

    pub(crate) fn set_app(&self, id: u64, value: bool) {
        if let Some(conn) = lock(&self.inner.current).as_mut().filter(|c| c.id == id) {
            conn.app = Some(value);
        }
    }

    pub(crate) fn cached_app(&self) -> Option<bool> {
        lock(&self.inner.current).as_ref().and_then(|c| c.app)
    }
}

/// How a failed daemon call reads to the service.
pub(crate) fn channel_error(e: RpcError) -> ChannelError {
    match e {
        RpcError::Unavailable(_) => ChannelError::Unavailable,
        RpcError::Rpc { code, message } => ChannelError::Failed { code, message },
    }
}

impl AppChannel for DaemonChannel {
    async fn local_id(&self) -> Result<PeerId, ChannelError> {
        Ok(self.link().await.map_err(channel_error)?.local_id)
    }

    async fn features(&self) -> Result<Features, ChannelError> {
        self.probe_features().await
    }

    async fn peers(&self) -> Result<Vec<PeerInfo>, ChannelError> {
        self.list_peers().await
    }

    async fn role_snapshot(&self) -> Result<RoleSnapshot, RemoveError> {
        self.daemon_role_snapshot().await
    }

    async fn remove_peer_if(&self, peer: &PeerId, version: &str) -> Result<(), RemoveError> {
        self.daemon_remove_peer_if(peer, version).await
    }

    async fn queued_ids(&self, peer: &PeerId) -> Result<Vec<String>, ChannelError> {
        self.app_queued_ids(peer).await
    }

    async fn cancel_queued(&self, id: &str) -> Result<(), ChannelError> {
        self.app_cancel_queued(id).await
    }

    async fn set_topic(&self, spec: TopicSpec) -> Result<(), ChannelError> {
        self.app_set_topic(spec).await
    }

    async fn remove_topic(&self, topic: &str) -> Result<(), ChannelError> {
        self.app_remove_topic(topic).await
    }

    async fn send(
        &self,
        peer: &PeerId,
        topic: &str,
        data: Value,
        mode: SendMode,
    ) -> Result<Sent, SendError> {
        self.app_send(peer, topic, data, mode).await
    }

    async fn subscribe(
        &self,
        topics: &[String],
    ) -> Result<UnboundedReceiver<ChannelEvent>, ChannelError> {
        self.subscribe_events(topics).await
    }
}
