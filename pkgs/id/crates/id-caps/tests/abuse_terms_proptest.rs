#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_caps::abuse_terms` (#18853, #2244, #20785, #4403).

use proptest::prelude::*;

use id_caps::abuse_terms::{
    AbuseTerms, DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS, MAX_BURST, MAX_WINDOW_SECS,
    RateTerms,
};

fn boundary_u32(max_bound: u32) -> impl Strategy<Value = u32> {
    prop_oneof![
        Just(0u32),
        Just(1u32),
        Just(max_bound.saturating_sub(1)),
        Just(max_bound),
        Just(max_bound.saturating_add(1)),
        Just(u32::MAX),
        0u32..=max_bound.saturating_add(64),
        any::<u32>(),
    ]
}

fn valid_rate_terms_strategy() -> impl Strategy<Value = RateTerms> {
    (1u32..=MAX_WINDOW_SECS).prop_flat_map(|window_secs| {
        (window_secs..=MAX_BURST).prop_map(move |burst| RateTerms::new(burst, window_secs))
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// `RateTerms::validate` succeeds if and only if:
    /// `1 <= window_secs <= MAX_WINDOW_SECS && window_secs <= burst <= MAX_BURST`.
    #[test]
    fn rate_terms_validate_matches_exact_iff_oracle(
        burst in boundary_u32(MAX_BURST),
        window_secs in boundary_u32(MAX_WINDOW_SECS),
    ) {
        let rate = RateTerms::new(burst, window_secs);
        let expected_ok = (1..=MAX_WINDOW_SECS).contains(&window_secs)
            && (window_secs..=MAX_BURST).contains(&burst);
        prop_assert_eq!(rate.validate().is_ok(), expected_ok);

        let terms = AbuseTerms { chat: rate };
        prop_assert_eq!(terms.validate().is_ok(), expected_ok);

        // `bucket_limits` must never panic even on invalid inputs (including window_secs == 0).
        let limits = rate.bucket_limits();
        prop_assert_eq!(limits.frame_burst, u64::from(burst));
        prop_assert_eq!(limits.frames_per_sec, u64::from(burst) / u64::from(window_secs.max(1)));
        prop_assert_eq!(limits.bytes_per_sec, 0);
        prop_assert_eq!(limits.byte_burst, 0);
    }

    /// Every valid `RateTerms` yields a non-zero sustained refill rate (`>= 1`),
    /// `frames_per_sec <= frame_burst`, and identical `authorized` / `pre_authorization`
    /// buckets with `max_connections_per_peer == usize::MAX`.
    #[test]
    fn valid_terms_produce_enforceable_chat_policy(rate in valid_rate_terms_strategy()) {
        prop_assert!(rate.validate().is_ok());
        let terms = AbuseTerms { chat: rate };
        prop_assert!(terms.validate().is_ok());

        let policy = terms.chat_policy();
        prop_assert_eq!(policy.authorized, policy.pre_authorization);
        prop_assert_eq!(policy.max_connections_per_peer, usize::MAX);
        prop_assert!(policy.authorized.frames_per_sec >= 1);
        prop_assert!(policy.authorized.frames_per_sec <= policy.authorized.frame_burst);
        prop_assert_eq!(policy.authorized.bytes_per_sec, 0);
        prop_assert_eq!(policy.authorized.byte_burst, 0);
    }

    /// `RateTerms` and `AbuseTerms` round-trip losslessly through both JSON and
    /// TOML, default to `(DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS)` when
    /// absent, and fail closed on unknown fields.
    #[test]
    fn json_and_toml_roundtrip_and_unknown_field_rejection(
        burst in 0u32..=MAX_BURST,
        window_secs in 0u32..=MAX_WINDOW_SECS,
        extra_key in "[a-z][a-z0-9_]{1,16}",
    ) {
        let rate = RateTerms::new(burst, window_secs);
        let terms = AbuseTerms { chat: rate };

        let json_str = serde_json::to_string(&terms).unwrap();
        let from_json: AbuseTerms = serde_json::from_str(&json_str).unwrap();
        prop_assert_eq!(from_json, terms);

        let toml_str = toml::to_string(&terms).unwrap();
        let from_toml: AbuseTerms = toml::from_str(&toml_str).unwrap();
        prop_assert_eq!(from_toml, terms);

        let default_terms: AbuseTerms = serde_json::from_str("{}").unwrap();
        prop_assert_eq!(
            default_terms.chat,
            RateTerms::new(DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS)
        );

        if extra_key != "chat" {
            let bad_json = format!(r#"{{"{extra_key}":1}}"#);
            prop_assert!(serde_json::from_str::<AbuseTerms>(&bad_json).is_err());
        }
        if extra_key != "burst" && extra_key != "window_secs" {
            let bad_rate = format!(r#"{{"burst":10,"window_secs":5,"{extra_key}":true}}"#);
            prop_assert!(serde_json::from_str::<RateTerms>(&bad_rate).is_err());
        }
    }
}
