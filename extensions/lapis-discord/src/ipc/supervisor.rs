//! Keeps Discord showing the desired presence: connects when Discord starts later, re-sends
//! the current activity after a (re)connect, reconnects on an application id change and
//! coalesces updates (only the latest is sent).

use std::future::Future;
use std::task::Poll;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::client::IpcClient;
use super::endpoint::{self, BoxedStream};
use crate::error::ErrorCode;
use crate::presence::{Activity, PresencePlan};
use crate::Result;

/// Opens a handshaken session for an application id.
pub trait Connector: Send + 'static {
    type Stream: AsyncRead + AsyncWrite + Unpin + Send + 'static;

    fn connect(
        &mut self,
        application_id: &str,
    ) -> impl Future<Output = Result<IpcClient<Self::Stream>>> + Send;
}

/// The real Discord: [`endpoint::connect`] then the handshake.
#[derive(Debug, Default, Clone, Copy)]
pub struct RealConnector;

impl Connector for RealConnector {
    type Stream = BoxedStream;

    async fn connect(&mut self, application_id: &str) -> Result<IpcClient<BoxedStream>> {
        let stream = endpoint::connect().await?;
        IpcClient::handshake(stream, application_id).await
    }
}

/// Reconnect delays: 1, 2, 4, 8, 16 s, then 30 s; reset after a successful connect.
#[derive(Debug, Clone, Default)]
pub struct Backoff {
    attempt: u32,
}

impl Backoff {
    pub const CAP: Duration = Duration::from_secs(30);

    /// The delay before the next attempt.
    pub fn next_delay(&mut self) -> Duration {
        let secs = 1u64 << self.attempt.min(5);
        self.attempt = self.attempt.saturating_add(1);
        Duration::from_secs(secs).min(Self::CAP)
    }

    pub fn reset(&mut self) {
        self.attempt = 0;
    }
}

/// Whether the supervisor holds a session, and for which application id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkState {
    Disconnected,
    Connected { application_id: String },
}

/// The reconnecting presence task. Dropping it aborts the task; [`Supervisor::shutdown`]
/// clears the activity first.
pub struct Supervisor {
    desired: Option<watch::Sender<Option<PresencePlan>>>,
    state: watch::Receiver<LinkState>,
    task: Option<JoinHandle<()>>,
}

impl Supervisor {
    /// Starts the task on the current tokio runtime; `pid` is the process Discord attributes
    /// the activity to.
    pub fn spawn<C: Connector>(connector: C, pid: u32) -> Supervisor {
        let (desired, rx) = watch::channel(None);
        let (state_tx, state) = watch::channel(LinkState::Disconnected);
        let task = tokio::spawn(run(connector, pid, rx, state_tx));
        Supervisor {
            desired: Some(desired),
            state,
            task: Some(task),
        }
    }

    /// Replaces the desired presence; `None` clears it (and never starts a connection).
    /// Updates made while a send is in flight or Discord is away are coalesced.
    pub fn set(&self, plan: Option<PresencePlan>) {
        if let Some(desired) = &self.desired {
            desired.send_replace(plan);
        }
    }

    /// The connection state, for status reporting.
    pub fn state(&self) -> watch::Receiver<LinkState> {
        self.state.clone()
    }

    /// Clears the activity if connected, closes the session and waits for the task.
    pub async fn shutdown(mut self) {
        self.desired = None;
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

struct Session<S> {
    client: IpcClient<S>,
    /// What Discord shows for us; `None` until the first send on this session.
    shown: Option<Option<Activity>>,
}

enum Either<A, B> {
    Left(A),
    Right(B),
}

/// Polls both futures, `a` first; the first to finish wins and the other is dropped (both
/// futures used here are cancel-safe). A tiny `select!` without tokio's `macros` feature.
async fn race<A: Future, B: Future>(a: A, b: B) -> Either<A::Output, B::Output> {
    let mut a = std::pin::pin!(a);
    let mut b = std::pin::pin!(b);
    std::future::poll_fn(|cx| {
        if let Poll::Ready(v) = a.as_mut().poll(cx) {
            return Poll::Ready(Either::Left(v));
        }
        if let Poll::Ready(v) = b.as_mut().poll(cx) {
            return Poll::Ready(Either::Right(v));
        }
        Poll::Pending
    })
    .await
}

enum Wake {
    Desired(bool),
    Lost,
    Frame,
}

async fn run<C: Connector>(
    mut connector: C,
    pid: u32,
    mut desired: watch::Receiver<Option<PresencePlan>>,
    state: watch::Sender<LinkState>,
) {
    let mut backoff = Backoff::default();
    let mut session: Option<Session<C::Stream>> = None;
    // Set after a failed attempt or a lost session: no attempt before this instant. Desired
    // changes during the wait are recorded but do not move it, so attempts keep the backoff
    // spacing.
    let mut retry_at: Option<Instant> = None;
    loop {
        let want = desired.borrow_and_update().clone();
        let id_changed = match (&session, &want) {
            (Some(s), Some(plan)) => s.client.application_id() != plan.application_id,
            _ => false,
        };
        if id_changed {
            if let Some(old) = session.take() {
                old.client.close().await;
            }
            state.send_replace(LinkState::Disconnected);
            backoff.reset();
            retry_at = None;
        }
        if session.is_none() {
            let Some(plan) = &want else {
                if desired.changed().await.is_err() {
                    return;
                }
                continue;
            };
            if let Some(at) = retry_at.filter(|at| Instant::now() < *at) {
                let slept = race(tokio::time::sleep_until(at), desired.changed()).await;
                if let Either::Right(Err(_)) = slept {
                    return;
                }
                continue;
            }
            retry_at = None;
            match connector.connect(&plan.application_id).await {
                Ok(client) => {
                    backoff.reset();
                    state.send_replace(LinkState::Connected {
                        application_id: plan.application_id.clone(),
                    });
                    session = Some(Session {
                        client,
                        shown: None,
                    });
                }
                Err(_) => {
                    retry_at = Some(Instant::now() + backoff.next_delay());
                    continue;
                }
            }
        }
        let Some(s) = session.as_mut() else { continue };
        let target = want.map(|plan| plan.activity);
        if s.shown.as_ref() != Some(&target) {
            let outcome = match s.client.set_activity(pid, target.as_ref()).await {
                Err(e) if e.code == ErrorCode::Rejected => {
                    match target.as_ref().and_then(Activity::standard_rpc_fallback) {
                        Some(fallback) => s.client.set_activity(pid, Some(&fallback)).await,
                        None => Err(e),
                    }
                }
                other => other,
            };
            match outcome {
                Ok(_) => s.shown = Some(target),
                // Discord refused this activity; keep the session and wait for a new one.
                Err(e) if e.code == ErrorCode::Rejected => s.shown = Some(target),
                Err(_) => {
                    session = None;
                    state.send_replace(LinkState::Disconnected);
                    retry_at = Some(Instant::now() + backoff.next_delay());
                    continue;
                }
            }
        }
        let wake = match race(desired.changed(), s.client.next_frame()).await {
            Either::Left(changed) => Wake::Desired(changed.is_ok()),
            Either::Right(Ok(_)) => Wake::Frame,
            Either::Right(Err(_)) => Wake::Lost,
        };
        match wake {
            Wake::Desired(true) | Wake::Frame => {}
            Wake::Desired(false) => {
                if let Some(mut s) = session.take() {
                    let _ = s.client.clear_activity(pid).await;
                    s.client.close().await;
                }
                state.send_replace(LinkState::Disconnected);
                return;
            }
            Wake::Lost => {
                session = None;
                state.send_replace(LinkState::Disconnected);
                retry_at = Some(Instant::now() + backoff.next_delay());
            }
        }
    }
}
