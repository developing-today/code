//! Property-based tests for `id_caps::abuse_terms` (run `224514z`).
//!
//! Covers `RateTerms::validate` boundary invariants, `bucket_limits`
//! arithmetic, `AbuseTerms::chat_policy` symmetry, and `serde_json`/`toml`
//! round-trips.

use id_caps::abuse_terms::{
    AbuseTerms, DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS, MAX_BURST, MAX_WINDOW_SECS,
    RateTerms,
};
use proptest::prelude::*;

fn arb_valid_rate_terms() -> impl Strategy<Value = RateTerms> {
    (1u32..=MAX_WINDOW_SECS).prop_flat_map(|window_secs| {
        (window_secs..=MAX_BURST).prop_map(move |burst| RateTerms::new(burst, window_secs))
    })
}

proptest! {
    #[test]
    fn rate_terms_validate_iff_within_bounds_and_burst_ge_window(
        burst in 0u32..=(MAX_BURST + 200),
        window_secs in 0u32..=(MAX_WINDOW_SECS + 200),
    ) {
        let rt = RateTerms::new(burst, window_secs);
        let expected_ok = (1..=MAX_BURST).contains(&burst)
            && (1..=MAX_WINDOW_SECS).contains(&window_secs)
            && burst >= window_secs;
        prop_assert_eq!(rt.validate().is_ok(), expected_ok);

        let terms = AbuseTerms { chat: rt };
        prop_assert_eq!(terms.validate().is_ok(), expected_ok);
    }

    #[test]
    fn valid_rate_terms_produce_positive_bucket_limits(rt in arb_valid_rate_terms()) {
        prop_assert!(rt.validate().is_ok());
        let limits = rt.bucket_limits();
        prop_assert_eq!(limits.frame_burst, u64::from(rt.burst));
        prop_assert_eq!(
            limits.frames_per_sec,
            u64::from(rt.burst) / u64::from(rt.window_secs)
        );
        prop_assert!(limits.frames_per_sec >= 1);
        prop_assert_eq!(limits.bytes_per_sec, 0);
        prop_assert_eq!(limits.byte_burst, 0);

        let policy = AbuseTerms { chat: rt }.chat_policy();
        prop_assert_eq!(policy.authorized, limits);
        prop_assert_eq!(policy.pre_authorization, limits);
        prop_assert_eq!(policy.max_connections_per_peer, usize::MAX);
    }

    #[test]
    fn bucket_limits_zero_window_does_not_divide_by_zero(burst in 0u32..=MAX_BURST) {
        let rt = RateTerms::new(burst, 0);
        let limits = rt.bucket_limits();
        prop_assert_eq!(limits.frames_per_sec, u64::from(burst));
        prop_assert_eq!(limits.frame_burst, u64::from(burst));
    }

    #[test]
    fn default_abuse_terms_match_historical_constants(_seed in 0u8..=1) {
        let terms = AbuseTerms::default();
        prop_assert_eq!(terms.chat.burst, DEFAULT_CHAT_BURST);
        prop_assert_eq!(terms.chat.window_secs, DEFAULT_CHAT_WINDOW_SECS);
        prop_assert!(terms.validate().is_ok());
    }

    #[test]
    fn abuse_terms_roundtrip_json_and_toml(rt in arb_valid_rate_terms()) {
        let terms = AbuseTerms { chat: rt };

        let json_res = serde_json::to_string(&terms);
        prop_assert!(json_res.is_ok());
        if let Ok(json) = json_res {
            let decoded: Result<AbuseTerms, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(terms));
        }

        let toml_res = toml::to_string(&terms);
        prop_assert!(toml_res.is_ok());
        if let Ok(text) = toml_res {
            let decoded: Result<AbuseTerms, _> = toml::from_str(&text);
            prop_assert_eq!(decoded.ok(), Some(terms));
        }
    }
}
