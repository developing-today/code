//! Property-based tests for `id_caps::abuse_terms` (Refs #18853, Refs #2244).
//!
//! Covers `RateTerms` and `AbuseTerms` validation domain boundaries,
//! `bucket_limits` / `chat_policy` conversion invariants (including divide-by-zero
//! defense), JSON serde round-trips, default deserialization, and
//! `deny_unknown_fields` enforcement.

use id_caps::abuse_terms::{
    AbuseTerms, DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS, MAX_BURST, MAX_WINDOW_SECS,
    RateTerms,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn rate_terms_and_abuse_terms_validate_exact_domain(
        burst in prop_oneof![
            Just(0u32),
            1u32..=MAX_BURST,
            (MAX_BURST + 1)..=(MAX_BURST + 1000),
        ],
        window_secs in prop_oneof![
            Just(0u32),
            1u32..=MAX_WINDOW_SECS,
            (MAX_WINDOW_SECS + 1)..=(MAX_WINDOW_SECS + 1000),
        ],
    ) {
        let rate = RateTerms::new(burst, window_secs);
        let expected_ok = burst >= 1
            && window_secs >= 1
            && burst <= MAX_BURST
            && window_secs <= MAX_WINDOW_SECS
            && burst >= window_secs;

        prop_assert_eq!(rate.validate().is_ok(), expected_ok);

        let terms = AbuseTerms { chat: rate };
        prop_assert_eq!(terms.validate().is_ok(), expected_ok);
    }

    #[test]
    fn bucket_limits_and_chat_policy_preserve_rates_and_zero_byte_caps(
        burst in 0u32..=(MAX_BURST + 500),
        window_secs in 0u32..=(MAX_WINDOW_SECS + 500),
    ) {
        let rate = RateTerms::new(burst, window_secs);
        let limits = rate.bucket_limits();

        prop_assert_eq!(limits.frame_burst, u64::from(burst));
        prop_assert_eq!(
            limits.frames_per_sec,
            u64::from(burst) / u64::from(window_secs.max(1))
        );
        prop_assert_eq!(limits.bytes_per_sec, 0);
        prop_assert_eq!(limits.byte_burst, 0);

        if rate.validate().is_ok() {
            prop_assert!(limits.frames_per_sec >= 1);
            prop_assert!(limits.frames_per_sec <= limits.frame_burst);
        }

        let terms = AbuseTerms { chat: rate };
        let policy = terms.chat_policy();
        prop_assert_eq!(policy.authorized, limits);
        prop_assert_eq!(policy.pre_authorization, limits);
        prop_assert_eq!(policy.max_connections_per_peer, usize::MAX);
    }

    #[test]
    fn json_roundtrip_default_deserialization_and_deny_unknown_fields(
        burst in 0u32..=MAX_BURST,
        window_secs in 0u32..=MAX_WINDOW_SECS,
        extra_key in "[a-z]{3,12}",
    ) {
        let terms = AbuseTerms {
            chat: RateTerms::new(burst, window_secs),
        };
        let encoded = serde_json::to_string(&terms)
            .map_err(|e| TestCaseError::fail(format!("serialize failed: {e}")))?;
        let decoded: AbuseTerms = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("deserialize failed: {e}")))?;
        prop_assert_eq!(decoded, terms);

        // Empty JSON object falls back to historical defaults.
        let defaulted: AbuseTerms = serde_json::from_str("{}")
            .map_err(|e| TestCaseError::fail(format!("default json failed: {e}")))?;
        prop_assert_eq!(defaulted, AbuseTerms::default());
        prop_assert_eq!(defaulted.chat.burst, DEFAULT_CHAT_BURST);
        prop_assert_eq!(defaulted.chat.window_secs, DEFAULT_CHAT_WINDOW_SECS);
        prop_assert!(defaulted.validate().is_ok());

        // Unknown fields on AbuseTerms and RateTerms are rejected.
        if extra_key != "chat" {
            let bad_terms = format!("{{\"{extra_key}\": 1}}");
            prop_assert!(serde_json::from_str::<AbuseTerms>(&bad_terms).is_err());
        }
        if extra_key != "burst" && extra_key != "window_secs" {
            let bad_rate = format!("{{\"burst\": 50, \"window_secs\": 10, \"{extra_key}\": 1}}");
            prop_assert!(serde_json::from_str::<RateTerms>(&bad_rate).is_err());
        }
    }
}
