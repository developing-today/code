//! Runtime frame handling for an authenticated serve-proxy broker leg.

use std::time::Duration;

use anyhow::Result;
use ed25519_dalek::VerifyingKey;

use crate::serve_proxy_leg::ServeProxyTransport;
use crate::serve_proxy_route::LiveLeg;
use crate::serve_proxy_session::SessionRegistry;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumeOutcome {
    Rejected,
    Replayed { frames: usize },
}

pub async fn handle_authenticated_resume<T: ServeProxyTransport>(
    _transport: &mut T,
    _live_leg: &mut LiveLeg,
    _sessions: &mut SessionRegistry,
    _authenticated_identity: &VerifyingKey,
    _now: Duration,
) -> Result<ResumeOutcome> {
    anyhow::bail!("RESUME handler is not implemented")
}
