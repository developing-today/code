#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::abuse_terms::{
    AbuseTerms, DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS, MAX_BURST, MAX_WINDOW_SECS,
    RateTerms,
};

#[test]
fn default_rate_and_abuse_terms_validate_cleanly() {
    let rate = RateTerms::default_chat();
    assert_eq!(rate.burst, DEFAULT_CHAT_BURST);
    assert_eq!(rate.window_secs, DEFAULT_CHAT_WINDOW_SECS);
    assert!(rate.validate().is_ok());

    let terms = AbuseTerms::default();
    assert_eq!(terms.chat, rate);
    assert!(terms.validate().is_ok());
}

#[test]
fn rate_terms_reject_zero_and_excessive_bounds() {
    assert!(RateTerms::new(0, DEFAULT_CHAT_WINDOW_SECS).validate().is_err());
    assert!(RateTerms::new(DEFAULT_CHAT_BURST, 0).validate().is_err());
    assert!(RateTerms::new(MAX_BURST + 1, 10).validate().is_err());
    assert!(RateTerms::new(10, MAX_WINDOW_SECS + 1).validate().is_err());
    assert!(RateTerms::new(MAX_BURST, MAX_WINDOW_SECS).validate().is_ok());
}

#[test]
fn abuse_terms_json_roundtrip_and_policy_derivation() {
    let terms = AbuseTerms {
        chat: RateTerms::new(25, 15),
    };
    assert!(terms.validate().is_ok());
    let _limits = terms.chat.bucket_limits();
    let _policy = terms.chat_policy();

    let encoded = serde_json::to_string(&terms).unwrap();
    let decoded: AbuseTerms = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, terms);
}
