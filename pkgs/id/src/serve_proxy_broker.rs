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

use crate::serve_proxy::{ErrorReason, Frame, INITIAL_CONNECTION_CREDIT, INITIAL_STREAM_CREDIT};
use crate::serve_proxy_leg::{DEFAULT_ESTABLISH_TIMEOUT, ServeProxyTransport, flush_live_leg};
use crate::serve_proxy_route::LiveLeg;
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

    /// Monotonic instant when this acceptor instance started.
    #[must_use]
    pub const fn started_at(&self) -> Instant {
        self.started_at
    }

    /// Iroh ALPN bytes registered for authenticated serve-proxy legs.
    #[must_use]
    pub const fn alpn() -> &'static [u8] {
        SERVE_PROXY_ALPN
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
        let Some(frame) = first else {
            return Ok(());
        };
        // Decode and validate the RESUME frame shape before acquiring the
        // shared session registry mutex so malformed frames never contend
        // with active connections and valid frames are decoded only once.
        let mut live_leg = LiveLeg::new();
        let prepared = match ResumeRequest::from_frame(&frame) {
            Ok(request) => {
                let mut sessions = self.sessions.lock().await;
                for (stream_id, _) in request.delivered() {
                    let Some(priority) = sessions.stream_priority(request.token(), *stream_id)
                    else {
                        continue;
                    };
                    let _ = live_leg.open_stream(*stream_id, priority);
                }
                prepare_authenticated_resume_request(
                    &request,
                    &mut live_leg,
                    &mut sessions,
                    &identity,
                    self.now(),
                )
            }
            Err(_malformed) => refuse_resume(&mut live_leg),
        };
        if let Err(error) = prepared {
            tracing::debug!("serve-proxy RESUME leg ended: {error:#}");
            return Ok(());
        }
        if let Err(error) = flush_live_leg(&mut live_leg, &mut transport).await {
            tracing::debug!("serve-proxy RESUME response write failed: {error:#}");
            return Ok(());
        }
        // Returning drops the connection, which would discard response
        // bytes the peer has not read yet. Keep the leg open until the peer
        // closes the connection, bounded so a silent peer cannot hold the
        // acceptor.
        let _ = tokio::time::timeout(DEFAULT_ESTABLISH_TIMEOUT, connection.closed()).await;
        drop(transport);
        Ok(())
    }
}

/// Outcome of handling one authenticated `RESUME` request on a live leg.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumeOutcome {
    /// The leg received a metadata-only ERROR and session replay state was
    /// unchanged.
    Rejected,
    /// The RESUME was accepted and `frames` replay DATA frames were queued and
    /// flushed after RESUME_ACK.
    Replayed {
        /// Number of unacknowledged replay `DATA` frames queued after `RESUME_ACK`.
        frames: usize,
    },
}

impl ResumeOutcome {
    /// Whether the `RESUME` request was accepted and replayed onto the live leg.
    #[must_use]
    pub const fn is_replayed(&self) -> bool {
        matches!(self, Self::Replayed { .. })
    }

    /// Whether the `RESUME` request was refused with a metadata-only `ERROR`.
    #[must_use]
    pub const fn is_rejected(&self) -> bool {
        matches!(self, Self::Rejected)
    }

    /// Number of replay `DATA` frames queued (`0` when rejected or caught up).
    #[must_use]
    pub const fn replayed_frames(&self) -> usize {
        match *self {
            Self::Rejected => 0,
            Self::Replayed { frames } => frames,
        }
    }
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

    let outcome =
        prepare_authenticated_resume(&frame, live_leg, sessions, authenticated_identity, now)?;
    flush_live_leg(live_leg, transport)
        .await
        .context("writing RESUME response to authenticated leg")?;
    Ok(outcome)
}

/// Validates one RESUME and queues its metadata response and replay frames.
/// Callers hold the session lock only for this synchronous phase, then release
/// it before flushing the live leg to the network.
pub fn prepare_authenticated_resume(
    frame: &Frame,
    live_leg: &mut LiveLeg,
    sessions: &mut SessionRegistry,
    authenticated_identity: &VerifyingKey,
    now: Duration,
) -> Result<ResumeOutcome> {
    let Ok(request) = ResumeRequest::from_frame(frame) else {
        return refuse_resume(live_leg);
    };
    prepare_authenticated_resume_request(&request, live_leg, sessions, authenticated_identity, now)
}

fn prepare_authenticated_resume_request(
    request: &ResumeRequest,
    live_leg: &mut LiveLeg,
    sessions: &mut SessionRegistry,
    authenticated_identity: &VerifyingKey,
    now: Duration,
) -> Result<ResumeOutcome> {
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
        return refuse_resume(live_leg);
    }

    let Ok(replay) = sessions.resume(request, authenticated_identity, now) else {
        return refuse_resume(live_leg);
    };

    let count = replay.len();
    let ack = ResumeAck::from_replay(request, &replay)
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
    Ok(ResumeOutcome::Replayed { frames: count })
}

fn refuse_resume(live_leg: &mut LiveLeg) -> Result<ResumeOutcome> {
    let error = Frame::error(ErrorReason::BrokerRefused, "RESUME refused");
    live_leg
        .enqueue_control(error)
        .map_err(|_refused| anyhow::anyhow!("live route refused RESUME error"))?;
    Ok(ResumeOutcome::Rejected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_outcome_predicates_and_frame_counts() {
        let rejected = ResumeOutcome::Rejected;
        assert!(rejected.is_rejected());
        assert!(!rejected.is_replayed());
        assert_eq!(rejected.replayed_frames(), 0);

        let caught_up = ResumeOutcome::Replayed { frames: 0 };
        assert!(caught_up.is_replayed());
        assert!(!caught_up.is_rejected());
        assert_eq!(caught_up.replayed_frames(), 0);

        let replayed = ResumeOutcome::Replayed { frames: 7 };
        assert!(replayed.is_replayed());
        assert!(!replayed.is_rejected());
        assert_eq!(replayed.replayed_frames(), 7);
    }

    #[test]
    fn protocol_observability_and_redacted_debug() {
        let protocol = ServeProxyProtocol::default();
        assert_eq!(ServeProxyProtocol::alpn(), SERVE_PROXY_ALPN);
        assert!(protocol.started_at() <= Instant::now());
        assert!(protocol.now() < Duration::from_secs(60));
        let debug = format!("{protocol:?}");
        assert!(debug.contains("ServeProxyProtocol"));
        assert!(debug.contains("<in-memory>"));
    }

    #[test]
    fn protocol_shares_registry_handle() {
        let shared = Arc::new(tokio::sync::Mutex::new(SessionRegistry::new()));
        let protocol = ServeProxyProtocol::with_sessions(Arc::clone(&shared));
        assert!(Arc::ptr_eq(&shared, &protocol.sessions()));
    }
}
