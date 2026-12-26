//! Defensive offline-replay verification suite for `id_caps::abuse_terms` (Refs #18853).
//!
//! Validates typed world-chat abuse terms: historical default rate constants,
//! strict lower/upper bound enforcement (`1..=MAX_BURST`, `1..=MAX_WINDOW_SECS`),
//! refusal of `burst < window_secs` (preventing zero-refill deadlocks), token
//! bucket projection without divide-by-zero, pre/post-auth policy symmetry, and
//! `serde(deny_unknown_fields)` rejection.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::abuse_terms::{
    AbuseTerms, DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS, MAX_BURST, MAX_WINDOW_SECS, RateTerms,
};

#[test]
fn default_chat_terms_match_historical_constants_and_validate() {
    let terms = AbuseTerms::default();
    assert_eq!(terms.chat, RateTerms::default_chat());
    assert_eq!(terms.chat.burst, DEFAULT_CHAT_BURST);
    assert_eq!(terms.chat.window_secs, DEFAULT_CHAT_WINDOW_SECS);
    assert_eq!(DEFAULT_CHAT_BURST, 50);
    assert_eq!(DEFAULT_CHAT_WINDOW_SECS, 10);
    assert!(terms.validate().is_ok());
}

#[test]
fn validate_rejects_zero_and_overbound_burst_or_window() {
    for invalid in [
        RateTerms::new(0, 1),
        RateTerms::new(1, 0),
        RateTerms::new(0, 0),
        RateTerms::new(MAX_BURST + 1, 10),
        RateTerms::new(MAX_WINDOW_SECS + 1, MAX_WINDOW_SECS + 1),
    ] {
        assert!(
            invalid.validate().is_err(),
            "expected {invalid:?} to fail validation"
        );
    }

    assert!(RateTerms::new(1, 1).validate().is_ok());
    assert!(
        RateTerms::new(MAX_BURST, MAX_WINDOW_SECS)
            .validate()
            .is_ok()
    );
}

#[test]
fn validate_rejects_burst_smaller_than_window_preventing_zero_refill() {
    let deadlocked = RateTerms::new(9, 10);
    assert!(deadlocked.validate().is_err());

    let terms = AbuseTerms { chat: deadlocked };
    let err = terms.validate().unwrap_err();
    assert!(
        format!("{err:#}").contains("chat rate term"),
        "expected error context for chat rate term, got: {err:#}"
    );

    // Exact 1 unit/sec boundary is valid.
    assert!(RateTerms::new(10, 10).validate().is_ok());
}

#[test]
fn bucket_limits_computes_integer_rate_and_guards_against_zero_window() {
    let default_limits = RateTerms::default_chat().bucket_limits();
    assert_eq!(default_limits.frames_per_sec, 5);
    assert_eq!(default_limits.frame_burst, 50);
    assert_eq!(default_limits.bytes_per_sec, 0);
    assert_eq!(default_limits.byte_burst, 0);

    // Non-divisible ratio truncates to whole units per second.
    let floored = RateTerms::new(25, 10).bucket_limits();
    assert_eq!(floored.frames_per_sec, 2);
    assert_eq!(floored.frame_burst, 25);

    // Unvalidated zero window must not panic with divide-by-zero.
    let zero_window = RateTerms::new(10, 0).bucket_limits();
    assert_eq!(zero_window.frames_per_sec, 10);
    assert_eq!(zero_window.frame_burst, 10);
}

#[test]
fn chat_policy_mirrors_bucket_across_pre_and_post_auth_with_unbounded_connections() {
    let custom = AbuseTerms {
        chat: RateTerms::new(120, 60),
    };
    assert!(custom.validate().is_ok());
    let policy = custom.chat_policy();
    let expected = custom.chat.bucket_limits();

    assert_eq!(policy.authorized, expected);
    assert_eq!(policy.pre_authorization, expected);
    assert_eq!(policy.max_connections_per_peer, usize::MAX);
}

#[test]
fn serde_roundtrip_default_fill_and_deny_unknown_fields() {
    let from_empty: AbuseTerms = serde_json::from_str("{}").unwrap();
    assert_eq!(from_empty, AbuseTerms::default());

    let custom = AbuseTerms {
        chat: RateTerms::new(100, 20),
    };
    let json = serde_json::to_string(&custom).unwrap();
    let decoded: AbuseTerms = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, custom);

    assert!(
        serde_json::from_str::<AbuseTerms>(
            r#"{"chat":{"burst":50,"window_secs":10},"unknown":true}"#
        )
        .is_err()
    );
    assert!(
        serde_json::from_str::<RateTerms>(r#"{"burst":50,"window_secs":10,"extra":1}"#).is_err()
    );
}
