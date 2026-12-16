#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::abuse_terms::{
    AbuseTerms, DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS, MAX_BURST, MAX_WINDOW_SECS, RateTerms,
};

#[test]
fn default_abuse_terms_validate_and_match_chat_policy_limits() {
    let terms = AbuseTerms::default();
    assert_eq!(terms.chat.burst, DEFAULT_CHAT_BURST);
    assert_eq!(terms.chat.window_secs, DEFAULT_CHAT_WINDOW_SECS);
    assert!(terms.validate().is_ok());

    let limits = terms.chat.bucket_limits();
    assert_eq!(limits.frame_burst, u64::from(DEFAULT_CHAT_BURST));
    assert_eq!(
        limits.frames_per_sec,
        u64::from(DEFAULT_CHAT_BURST) / u64::from(DEFAULT_CHAT_WINDOW_SECS)
    );
    assert_eq!(limits.bytes_per_sec, 0);
    assert_eq!(limits.byte_burst, 0);

    let policy = terms.chat_policy();
    assert_eq!(policy.authorized, limits);
    assert_eq!(policy.pre_authorization, limits);
    assert_eq!(policy.max_connections_per_peer, usize::MAX);
}

#[test]
fn rate_terms_reject_zero_bounds_and_unrecoverable_refill() {
    assert!(RateTerms::new(0, 10).validate().is_err());
    assert!(RateTerms::new(10, 0).validate().is_err());
    assert!(RateTerms::new(MAX_BURST + 1, 10).validate().is_err());
    assert!(
        RateTerms::new(MAX_BURST, MAX_WINDOW_SECS + 1)
            .validate()
            .is_err()
    );
    // Burst smaller than window would integer-divide to 0 units/sec.
    assert!(RateTerms::new(5, 10).validate().is_err());
}

#[test]
fn boundary_rate_terms_and_json_round_trip() {
    let min_valid = RateTerms::new(1, 1);
    assert!(min_valid.validate().is_ok());
    assert_eq!(min_valid.bucket_limits().frames_per_sec, 1);

    let max_valid = RateTerms::new(MAX_BURST, MAX_WINDOW_SECS);
    assert!(max_valid.validate().is_ok());

    let terms = AbuseTerms { chat: max_valid };
    let encoded = serde_json::to_string(&terms).unwrap();
    let decoded: AbuseTerms = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, terms);
}
