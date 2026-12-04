//! Runtime frame handling for an authenticated serve-proxy broker leg.
//!
//! The connection acceptor supplies the identity established by its
//! authentication layer. The RESUME frame never supplies or overrides that
//! identity. A resumed connection must pass a fresh [`LiveLeg`] with every
//! restored stream registered and its negotiated scheduler priority; this
//! gives replay the same credit accounting and scheduling path as new DATA.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use ed25519_dalek::VerifyingKey;

use crate::serve_proxy::{
    ErrorReason, Frame, FrameType, INITIAL_CONNECTION_CREDIT, INITIAL_STREAM_CREDIT,
};
use crate::serve_proxy_leg::{ServeProxyTransport, flush_live_leg};
use crate::serve_proxy_route::LiveLeg;
use crate::serve_proxy_session::{ResumeAck, ResumeRequest, SessionRegistry};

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
