#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::abuse_terms::{
    AbuseTerms, DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS, MAX_BURST, MAX_WINDOW_SECS,
    RateTerms,
};

#[test]
fn default_abuse_terms_validate_and_match_constants() {
    assert_eq!(DEFAULT_CHAT_BURST, 50);
    assert_eq!(DEFAULT_CHAT_WINDOW_SECS, 10);
    assert_eq!(MAX_BURST, 10_000);
    assert_eq!(MAX_WINDOW_SECS, 3_600);

    let terms = AbuseTerms::default();
    terms.validate().unwrap();
    let limits = terms.chat.bucket_limits();
    assert_eq!(limits.frame_burst, u64::from(DEFAULT_CHAT_BURST));
    assert_eq!(limits.frames_per_sec, 5);
    assert_eq!(limits.bytes_per_sec, 0);
}

#[test]
fn rate_terms_reject_zero_overbound_and_unrecoverable_ratios() {
    assert!(RateTerms::new(0, 10).validate().is_err());
    assert!(RateTerms::new(10, 0).validate().is_err());
    assert!(RateTerms::new(MAX_BURST + 1, 10).validate().is_err());
    assert!(RateTerms::new(MAX_WINDOW_SECS + 1, MAX_WINDOW_SECS + 1).validate().is_err());
    assert!(RateTerms::new(5, 10).validate().is_err());
    assert!(RateTerms::new(10, 10).validate().is_ok());
}

#[test]
fn chat_policy_mirrors_bucket_limits() {
    let terms = AbuseTerms {
        chat: RateTerms::new(100, 20),
    };
    terms.validate().unwrap();
    let policy = terms.chat_policy();
    assert_eq!(policy.authorized.frame_burst, 100);
    assert_eq!(policy.authorized.frames_per_sec, 5);
}
