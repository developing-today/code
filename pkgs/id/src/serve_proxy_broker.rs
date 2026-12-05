//! Runtime frame handling for an authenticated serve-proxy broker leg.
//!
//! The connection acceptor supplies the identity established by its
//! authentication layer. The RESUME frame never supplies or overrides that
//! identity. A resumed connection must pass a fresh [`LiveLeg`] with every
//! restored stream registered and its negotiated scheduler priority; this
//! gives replay the same credit accounting and scheduling path as new DATA.

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use ed25519_dalek::VerifyingKey;
use iroh::endpoint::Connection;
use iroh::protocol::{AcceptError, ProtocolHandler};

use crate::serve_proxy::{
    ErrorReason, Frame, FrameType, INITIAL_CONNECTION_CREDIT, INITIAL_STREAM_CREDIT,
};
use crate::serve_proxy_leg::{DEFAULT_ESTABLISH_TIMEOUT, ServeProxyTransport, flush_live_leg};
use crate::serve_proxy_route::LiveLeg;
use crate::serve_proxy_scheduler::StreamPriority;
use crate::serve_proxy_session::{ResumeAck, ResumeRequest, SessionRegistry};

/// Iroh ALPN registered by `id serve` for authenticated serve-proxy legs.
pub const SERVE_PROXY_ALPN: &[u8] = b"id-serve-proxy/1";

/// The in-memory resume state shared by the serve-proxy acceptor.
pub type SharedSessionRegistry = Arc<tokio::sync::Mutex<SessionRegistry>>;

/// Authenticated Iroh acceptor for the serve-proxy leg protocol.
#[derive(Clone)]
pub struct ServeProxyProtocol {
    sessions: SharedSessionRegistry,
    started_at: Instant,
}

impl std::fmt::Debug for ServeProxyProtocol {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ServeProxyProtocol")
            .field("sessions", &"<in-memory>")
            .finish_non_exhaustive()
    }
}

impl ServeProxyProtocol {
    /// Starts an acceptor with a fresh, process-local session registry.
    #[must_use]
    pub fn new() -> Self {
        Self::with_sessions(Arc::new(tokio::sync::Mutex::new(SessionRegistry::new())))
    }

    /// Starts an acceptor that shares the supplied process-local registry.
    #[must_use]
    pub fn with_sessions(sessions: SharedSessionRegistry) -> Self {
        Self {
            sessions,
            started_at: Instant::now(),
        }
    }

    /// Shared registry for broker session issuance and replay recording.
    #[must_use]
    pub fn sessions(&self) -> SharedSessionRegistry {
        Arc::clone(&self.sessions)
    }

    /// Monotonic process-local time for resume-window transitions.
    #[must_use]
    pub fn now(&self) -> Duration {
        self.started_at.elapsed()
    }
}

impl Default for ServeProxyProtocol {
    fn default() -> Self {
        Self::new()
    }
}

impl ProtocolHandler for ServeProxyProtocol {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        let identity = match VerifyingKey::from_bytes(connection.remote_id().as_bytes()) {
            Ok(identity) => identity,
            Err(_invalid_identity) => return Ok(()),
        };
        let accepted =
            tokio::time::timeout(DEFAULT_ESTABLISH_TIMEOUT, connection.accept_bi()).await;
        let Ok(Ok((send, recv))) = accepted else {
            return Ok(());
        };
        let stream = tokio::io::join(recv, send);
        let mut transport = crate::serve_proxy_leg::ByteStreamLeg::new(stream);
        let first =
            match tokio::time::timeout(DEFAULT_ESTABLISH_TIMEOUT, transport.recv_typed_frame())
                .await
            {
                Ok(Ok(first)) => first,
                Ok(Err(error)) => {
                    tracing::debug!("serve-proxy RESUME frame rejected: {error:#}");
                    return Ok(());
                }
                Err(_timeout) => return Ok(()),
            };
        let mut live_leg = LiveLeg::new();
        if let Some(frame) = &first
            && let Ok(request) = ResumeRequest::from_frame(frame)
        {
            // Stream priorities are not carried by RESUME. Until the broker
            // session lifecycle stores negotiated priorities, restore them
            // as interactive so the per-stream replay order is preserved.
            for (stream_id, _) in request.delivered() {
                let _ = live_leg.open_stream(*stream_id, StreamPriority::Interactive);
            }
        }
        let mut transport = PrefetchedTransport {
            inner: transport,
            first: Some(first),
        };
        let mut sessions = self.sessions.lock().await;
        if let Err(error) = handle_authenticated_resume(
            &mut transport,
            &mut live_leg,
            &mut sessions,
            &identity,
            self.now(),
        )
        .await
        {
            tracing::debug!("serve-proxy RESUME leg ended: {error:#}");
        }
        Ok(())
    }
}

/// Replays the already-read frame to the shared handler after the acceptor
/// uses its bounded RESUME vector to restore the leg-local stream table.
struct PrefetchedTransport<T> {
    inner: T,
    first: Option<Option<Frame>>,
}

impl<T: ServeProxyTransport> ServeProxyTransport for PrefetchedTransport<T> {
    async fn send_typed_frame(&mut self, frame: &Frame) -> Result<()> {
        self.inner.send_typed_frame(frame).await
    }

    async fn recv_typed_frame(&mut self) -> Result<Option<Frame>> {
        if let Some(first) = self.first.take() {
            Ok(first)
        } else {
            self.inner.recv_typed_frame().await
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumeOutcome {
    /// The leg received a metadata-only ERROR and session replay state was
    /// unchanged.
    Rejected,
    /// The RESUME was accepted and `frames` replay DATA frames were queued and
    /// flushed after RESUME_ACK.
    Replayed { frames: usize },
}

/// Reads one frame from an already-authenticated leg and handles it as RESUME.
///
/// `authenticated_identity` comes from the leg acceptor's authentication
/// context; it is never read from the frame. `live_leg` must be newly
/// initialized with the restored streams and their negotiated priorities.
/// Any validation or route-preflight refusal sends a generic broker-refused
/// ERROR without changing session state. An accepted request queues a
/// RESUME_ACK followed by the exact unacknowledged tail through the live
/// scheduler and credit windows.
pub async fn handle_authenticated_resume<T: ServeProxyTransport>(
    transport: &mut T,
    live_leg: &mut LiveLeg,
    sessions: &mut SessionRegistry,
    authenticated_identity: &VerifyingKey,
    now: Duration,
) -> Result<ResumeOutcome> {
    let Some(frame) = transport
        .recv_typed_frame()
        .await
        .context("reading RESUME frame from authenticated leg")?
    else {
        bail!("authenticated leg closed before RESUME frame");
    };

    let Ok(request) = ResumeRequest::from_frame(&frame) else {
        return refuse_resume(transport, live_leg).await;
    };

    // This is a newly established leg. Every stream in the signed vector
    // must already be restored on its live route before the registry can
    // consume acknowledgements or clear the dead-leg marker.
    if request
        .delivered()
        .iter()
        .any(|(stream_id, _)| live_leg.stream_available(*stream_id) != Some(INITIAL_STREAM_CREDIT))
        || live_leg.connection_available() != INITIAL_CONNECTION_CREDIT
        || live_leg.queued_frames() != 0
    {
        return refuse_resume(transport, live_leg).await;
    }

    let Ok(replay) = sessions.resume(&request, authenticated_identity, now) else {
        return refuse_resume(transport, live_leg).await;
    };

    let count = replay.len();
    let ack = ResumeAck::from_replay(&request, &replay)
        .and_then(|ack| ack.to_frame())
        .map_err(|_malformed| anyhow::anyhow!("building RESUME_ACK replay positions"))?;
    live_leg
        .enqueue_control(ack)
        .map_err(|_refused| anyhow::anyhow!("live route refused RESUME_ACK"))?;
    for frame in replay {
        live_leg
            .send_data(frame)
            .map_err(|_refused| anyhow::anyhow!("live route refused replay DATA"))?;
    }
    flush_live_leg(live_leg, transport)
        .await
        .context("writing RESUME_ACK and replay frames to authenticated leg")?;
    Ok(ResumeOutcome::Replayed { frames: count })
}

async fn refuse_resume<T: ServeProxyTransport>(
    transport: &mut T,
    live_leg: &mut LiveLeg,
) -> Result<ResumeOutcome> {
    let error = Frame::error(ErrorReason::BrokerRefused, "RESUME refused");
    live_leg
        .enqueue_control(error)
        .map_err(|_refused| anyhow::anyhow!("live route refused RESUME error"))?;
    flush_live_leg(live_leg, transport)
        .await
        .context("writing RESUME refusal to authenticated leg")?;
    Ok(ResumeOutcome::Rejected)
}
