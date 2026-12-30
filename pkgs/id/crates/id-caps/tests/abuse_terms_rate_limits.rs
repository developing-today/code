#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::abuse_terms::{
    AbuseTerms, DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS, MAX_BURST, MAX_WINDOW_SECS, RateTerms,
};

#[test]
fn rate_terms_and_abuse_terms_bounds_validation() {
    let defaults = AbuseTerms::default();
    assert_eq!(defaults.chat.burst, DEFAULT_CHAT_BURST);
    assert_eq!(defaults.chat.window_secs, DEFAULT_CHAT_WINDOW_SECS);
    defaults.validate().unwrap();

    let _limits = defaults.chat.bucket_limits();
    let _policy = defaults.chat_policy();

    RateTerms::new(1, 1).validate().unwrap();
    RateTerms::new(MAX_BURST, MAX_WINDOW_SECS)
        .validate()
        .unwrap();

    assert!(RateTerms::new(0, 10).validate().is_err());
    assert!(RateTerms::new(10, 0).validate().is_err());
    assert!(RateTerms::new(MAX_BURST + 1, 10).validate().is_err());
    assert!(RateTerms::new(10, MAX_WINDOW_SECS + 1).validate().is_err());
}
