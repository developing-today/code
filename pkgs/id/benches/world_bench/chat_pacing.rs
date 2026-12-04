use std::time::Duration;

use id_caps::abuse_terms::{AbuseTerms, RateTerms};

/// Pace benchmark chat frames below the world's default per-participant
/// abuse bucket, leaving 25% headroom so S1 measures the carrier rather
/// than the chat refusal path.
pub fn session_chat_interval() -> Duration {
    interval_for(AbuseTerms::default().chat)
}

/// Minimum inter-send interval with 25% headroom for a valid chat rate term.
pub fn interval_for(terms: RateTerms) -> Duration {
    assert!(terms.burst > 0, "chat rate burst must be positive");
    assert!(terms.window_secs > 0, "chat rate window must be positive");

    let window_ms = u64::from(terms.window_secs) * 1_000;
    let refill_ms = window_ms.div_ceil(u64::from(terms.burst));
    Duration::from_millis(refill_ms + refill_ms.div_ceil(4))
}
