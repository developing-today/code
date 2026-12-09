#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::abuse_terms::{
    AbuseTerms, DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS, MAX_BURST, MAX_WINDOW_SECS,
    RateTerms,
};

#[test]
fn default_abuse_terms_are_valid_and_match_constants() {
    let terms = AbuseTerms::default();
    assert_eq!(terms.chat.burst, DEFAULT_CHAT_BURST);
    assert_eq!(terms.chat.window_secs, DEFAULT_CHAT_WINDOW_SECS);
    assert!(terms.validate().is_ok());
    let _policy = terms.chat_policy();
}

#[test]
fn zero_burst_or_zero_window_fails_validation() {
    assert!(RateTerms::new(0, 10).validate().is_err());
    assert!(RateTerms::new(10, 0).validate().is_err());
}

#[test]
fn bounds_accept_exact_maximums_and_reject_above_maximums() {
    let at_max = RateTerms::new(MAX_BURST, MAX_WINDOW_SECS);
    assert!(at_max.validate().is_ok());
    let _limits = at_max.bucket_limits();

    assert!(RateTerms::new(MAX_BURST + 1, 10).validate().is_err());
    assert!(RateTerms::new(10, MAX_WINDOW_SECS + 1).validate().is_err());
}
