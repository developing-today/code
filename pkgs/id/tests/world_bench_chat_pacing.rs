use std::time::Duration;

use id_caps::abuse_terms::{AbuseTerms, MAX_BURST, MAX_WINDOW_SECS, RateTerms};
use proptest::prelude::*;

#[path = "../benches/world_bench/chat_pacing.rs"]
mod chat_pacing;

proptest! {
    /// Oracle: one send per computed interval never exceeds the configured
    /// token-bucket refill rate, for every valid abuse term.
    #[test]
    fn chat_spacing_stays_within_valid_rate_terms(
        burst in 1u32..=MAX_BURST,
        window_secs in 1u32..=MAX_WINDOW_SECS,
    ) {
        let interval = chat_pacing::interval_for(RateTerms::new(burst, window_secs));
        prop_assert!(
            interval.as_millis() * u128::from(burst) >= u128::from(window_secs) * 1_000
        );
    }
}

#[test]
fn default_chat_spacing_leaves_headroom_for_the_world_abuse_bucket() {
    let spacing = chat_pacing::session_chat_interval();
    assert_eq!(spacing, Duration::from_millis(250));

    let default = AbuseTerms::default().chat;
    assert!(
        spacing.as_millis() * u128::from(default.burst) > u128::from(default.window_secs) * 1_000
    );
}
