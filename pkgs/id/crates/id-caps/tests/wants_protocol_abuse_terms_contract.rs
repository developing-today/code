//! `WANTS_PROTOCOL.md` vs `id_caps::abuse_terms` drift-check contract tests.
//!
//! Pins the undocumented `id_caps::abuse_terms` public contract (#18853 / IDEA-0510):
//! - Public constants (`DEFAULT_CHAT_BURST`, `DEFAULT_CHAT_WINDOW_SECS`,
//!   `MAX_BURST`, `MAX_WINDOW_SECS`).
//! - `RateTerms::new`, `RateTerms::default_chat`, `RateTerms::validate`, and
//!   `RateTerms::bucket_limits`.
//! - `AbuseTerms::default`, `AbuseTerms::validate`, and `AbuseTerms::chat_policy`.
//! - `serde_json` and `toml` round-trips, `{}` default deserialization, and
//!   `#[serde(deny_unknown_fields)]` enforcement.

use id_caps::abuse_terms::{
    AbuseTerms, DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS, MAX_BURST, MAX_WINDOW_SECS, RateTerms,
};
use proptest::prelude::*;

#[test]
fn abuse_terms_constants_and_default_policy_are_pinned() {
    assert_eq!(DEFAULT_CHAT_BURST, 50);
    assert_eq!(DEFAULT_CHAT_WINDOW_SECS, 10);
    assert_eq!(MAX_BURST, 10_000);
    assert_eq!(MAX_WINDOW_SECS, 3_600);

    let default_rate = RateTerms::default_chat();
    assert_eq!(default_rate, RateTerms::new(50, 10));

    let terms = AbuseTerms::default();
    assert_eq!(terms.chat, default_rate);
    assert!(terms.validate().is_ok());

    let policy = terms.chat_policy();
    assert_eq!(policy.authorized, policy.pre_authorization);
    assert_eq!(policy.authorized.frames_per_sec, 5);
    assert_eq!(policy.authorized.frame_burst, 50);
    assert_eq!(policy.authorized.bytes_per_sec, 0);
    assert_eq!(policy.authorized.byte_burst, 0);
    assert_eq!(policy.max_connections_per_peer, usize::MAX);
}

#[test]
fn rate_terms_and_abuse_terms_validate_boundaries() {
    assert!(RateTerms::new(1, 1).validate().is_ok());
    assert!(
        RateTerms::new(MAX_BURST, MAX_WINDOW_SECS)
            .validate()
            .is_ok()
    );
    assert!(
        RateTerms::new(MAX_WINDOW_SECS, MAX_WINDOW_SECS)
            .validate()
            .is_ok()
    );

    for (burst, window, needle) in [
        (0, 1, "at least 1"),
        (1, 0, "at least 1 second"),
        (MAX_BURST + 1, 1, "exceeds the bound"),
        (MAX_BURST, MAX_WINDOW_SECS + 1, "exceeds the bound"),
        (9, 10, "never refill"),
    ] {
        match RateTerms::new(burst, window).validate() {
            Ok(()) => assert_eq!(0, 1, "expected error for {burst}/{window}"),
            Err(err) => {
                let msg = format!("{err}");
                assert!(msg.contains(needle), "{burst}/{window}: {msg}");
            }
        }
    }

    let bad_terms = AbuseTerms {
        chat: RateTerms::new(5, 10),
    };
    match bad_terms.validate() {
        Ok(()) => assert_eq!(0, 1, "expected AbuseTerms::validate to fail"),
        Err(err) => {
            let msg = format!("{err:#}");
            assert!(msg.starts_with("chat rate term"), "unexpected msg: {msg}");
        }
    }
}

#[test]
fn abuse_terms_serde_json_toml_defaults_and_deny_unknown_fields() {
    let terms = AbuseTerms {
        chat: RateTerms::new(120, 60),
    };

    let json = match serde_json::to_string(&terms) {
        Ok(s) => s,
        Err(err) => {
            assert_eq!(format!("{err}"), "", "json serialization failed");
            return;
        }
    };
    assert_eq!(json, r#"{"chat":{"burst":120,"window_secs":60}}"#);
    assert_eq!(serde_json::from_str::<AbuseTerms>(&json).ok(), Some(terms));
    assert_eq!(
        serde_json::from_str::<AbuseTerms>("{}").ok(),
        Some(AbuseTerms::default())
    );

    assert!(serde_json::from_str::<AbuseTerms>(r#"{"unknown":1}"#).is_err());
    assert!(
        serde_json::from_str::<AbuseTerms>(r#"{"chat":{"burst":10,"window_secs":5,"extra":true}}"#)
            .is_err()
    );
    assert!(serde_json::from_str::<AbuseTerms>(r#"{"chat":{"burst":10}}"#).is_err());

    let toml_text = match toml::to_string(&terms) {
        Ok(s) => s,
        Err(err) => {
            assert_eq!(format!("{err}"), "", "toml serialization failed");
            return;
        }
    };
    assert_eq!(toml::from_str::<AbuseTerms>(&toml_text).ok(), Some(terms));
}

proptest! {
    #[test]
    fn prop_valid_rate_terms_validate_and_bucket_limits_match(
        window in 1_u32..=MAX_WINDOW_SECS,
        extra in 0_u32..=(MAX_BURST - MAX_WINDOW_SECS),
    ) {
        let burst = window.saturating_add(extra).min(MAX_BURST);
        let rate = RateTerms::new(burst, window);
        prop_assert!(rate.validate().is_ok());

        let limits = rate.bucket_limits();
        prop_assert_eq!(limits.frame_burst, u64::from(burst));
        prop_assert_eq!(limits.frames_per_sec, u64::from(burst) / u64::from(window));
        prop_assert!(limits.frames_per_sec >= 1);
        prop_assert_eq!(limits.bytes_per_sec, 0);
        prop_assert_eq!(limits.byte_burst, 0);
    }

    #[test]
    fn prop_rate_terms_rejects_burst_smaller_than_window(
        window in 2_u32..=MAX_WINDOW_SECS,
        offset in 1_u32..=MAX_WINDOW_SECS,
    ) {
        let burst = window - (offset % (window - 1)).max(1);
        prop_assert!(burst >= 1 && burst < window);
        prop_assert!(RateTerms::new(burst, window).validate().is_err());
    }

    #[test]
    fn prop_abuse_terms_json_roundtrip_and_chat_policy_symmetry(
        window in 1_u32..=MAX_WINDOW_SECS,
        extra in 0_u32..=(MAX_BURST - MAX_WINDOW_SECS),
    ) {
        let burst = window.saturating_add(extra).min(MAX_BURST);
        let terms = AbuseTerms {
            chat: RateTerms::new(burst, window),
        };
        let json = match serde_json::to_string(&terms) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("json encode failed: {err}"))),
        };
        let parsed = match serde_json::from_str::<AbuseTerms>(&json) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("json decode failed: {err}"))),
        };
        prop_assert_eq!(parsed, terms);

        let policy = terms.chat_policy();
        prop_assert_eq!(policy.authorized, policy.pre_authorization);
        prop_assert_eq!(policy.max_connections_per_peer, usize::MAX);
    }
}
