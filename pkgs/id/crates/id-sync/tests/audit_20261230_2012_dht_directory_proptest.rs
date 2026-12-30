//! Property-based tests for [`id_sync::dht::directory`].
//!
//! Covers [`validate`] selector syntax across all 6 valid kinds and 1..=64
//! lowercase ASCII/digit/hyphen/underscore names, invalid kind/length/charset
//! rejection, and [`Directory::new`] 1..=32 service allowlist bounds.

use id_sync::dht::directory::{ALPN, Directory, MAX_PEERS, validate};
use proptest::prelude::*;

fn arb_valid_kind() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("room"),
        Just("server"),
        Just("peer"),
        Just("presence"),
        Just("board"),
        Just("replay"),
    ]
}

fn arb_valid_name() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,64}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn validate_accepts_every_well_formed_selector_and_rejects_malformed(
        kind in arb_valid_kind(),
        name in arb_valid_name(),
        bad_kind in "[a-z]{1,12}",
        upper_char in prop::sample::select(vec!['A', 'Z', 'M']),
        bad_punct in prop::sample::select(vec!['/', '.', ' ', ':', '*', '@']),
    ) {
        prop_assert_eq!(ALPN, b"/id/public-services/1");
        prop_assert_eq!(MAX_PEERS, 32);

        let selector = format!("{kind}:{name}");
        prop_assert!(validate(&selector).is_ok());

        // Missing colon is rejected.
        prop_assert!(validate(&name).is_err());

        // Empty name is rejected.
        let empty_name = format!("{kind}:");
        prop_assert!(validate(&empty_name).is_err());

        // Over-64-char name is rejected.
        let too_long = format!("{kind}:{}", "a".repeat(65));
        prop_assert!(validate(&too_long).is_err());

        // Uppercase letter in name is rejected.
        let with_upper = format!("{kind}:{upper_char}a");
        prop_assert!(validate(&with_upper).is_err());

        // Disallowed punctuation in name is rejected.
        let with_punct = format!("{kind}:a{bad_punct}b");
        prop_assert!(validate(&with_punct).is_err());

        // Unknown kind is rejected.
        if !matches!(
            bad_kind.as_str(),
            "room" | "server" | "peer" | "presence" | "board" | "replay"
        ) {
            let unknown_kind = format!("{bad_kind}:{name}");
            prop_assert!(validate(&unknown_kind).is_err());
        }
    }

    #[test]
    fn directory_new_enforces_service_count_and_selector_validity(
        count in 1_usize..=32_usize,
        kind in arb_valid_kind(),
    ) {
        // Empty allowlist is rejected.
        prop_assert!(Directory::new(Vec::new()).is_err());

        // 1..=32 valid selectors succeed.
        let valid_services: Vec<String> = (0..count)
            .map(|i| format!("{kind}:svc-{i}"))
            .collect();
        prop_assert!(Directory::new(valid_services.clone()).is_ok());

        // 33 selectors exceed the 32-entry cap.
        let too_many: Vec<String> = (0..33)
            .map(|i| format!("{kind}:svc-{i}"))
            .collect();
        prop_assert!(Directory::new(too_many).is_err());

        // Any single invalid selector fails the whole allowlist.
        let mut with_invalid = valid_services;
        with_invalid[0] = "invalid:Bad/Name".to_owned();
        prop_assert!(Directory::new(with_invalid).is_err());
    }
}
