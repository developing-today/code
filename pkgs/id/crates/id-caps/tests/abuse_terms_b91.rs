#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::abuse_terms::{
    AbuseTerms, DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS, MAX_BURST, MAX_WINDOW_SECS,
    RateTerms,
};

#[test]
fn default_abuse_terms_validate_and_produce_chat_policy() {
    let terms = AbuseTerms::default();
    assert_eq!(terms.chat.burst, DEFAULT_CHAT_BURST);
    assert_eq!(terms.chat.window_secs, DEFAULT_CHAT_WINDOW_SECS);
    assert!(terms.validate().is_ok());

    let policy = terms.chat_policy();
    assert_eq!(policy.authorized, policy.pre_authorization);
    assert_eq!(policy.authorized.frame_burst, u64::from(DEFAULT_CHAT_BURST));
    assert_eq!(
        policy.authorized.frames_per_sec,
        u64::from(DEFAULT_CHAT_BURST) / u64::from(DEFAULT_CHAT_WINDOW_SECS)
    );
}

#[test]
fn rate_terms_reject_zero_over_bound_and_under_window_burst() {
    assert!(RateTerms::new(0, 10).validate().is_err());
    assert!(RateTerms::new(10, 0).validate().is_err());
    assert!(RateTerms::new(MAX_BURST + 1, 10).validate().is_err());
    assert!(RateTerms::new(MAX_WINDOW_SECS + 1, MAX_WINDOW_SECS + 1).validate().is_err());
    assert!(RateTerms::new(5, 10).validate().is_err());
    assert!(RateTerms::new(10, 10).validate().is_ok());
}

#[test]
fn abuse_terms_serde_rejects_unknown_fields() {
    let bad_json = r#"{"chat":{"burst":50,"window_secs":10},"extra":true}"#;
    assert!(serde_json::from_str::<AbuseTerms>(bad_json).is_err());
}
