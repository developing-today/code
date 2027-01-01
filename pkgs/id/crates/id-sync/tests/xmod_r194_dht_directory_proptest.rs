//! Property-based tests for [`id_sync::dht::directory`] selector validation and
//! allowlist construction (`Refs #29141`).
//!
//! Covers [`validate`] acceptance of all 6 allowed kinds with 1..=64 lowercase
//! ASCII/digit/hyphen/underscore names, rejection of malformed selectors,
//! [`Directory::new`] 1..=32 cardinality bounds, and `ALPN` / `MAX_PEERS` constants.

use id_sync::dht::directory::{ALPN, Directory, MAX_PEERS, validate};
use proptest::prelude::*;

const VALID_KINDS: [&str; 6] = ["room", "server", "peer", "presence", "board", "replay"];

fn arb_valid_kind() -> impl Strategy<Value = &'static str> {
    (0usize..VALID_KINDS.len()).prop_map(|i| VALID_KINDS[i])
}

fn arb_valid_name() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,64}"
}

fn arb_valid_selector() -> impl Strategy<Value = String> {
    (arb_valid_kind(), arb_valid_name()).prop_map(|(k, n)| format!("{k}:{n}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn validate_accepts_every_valid_kind_and_1_to_64_char_name(
        selector in arb_valid_selector(),
    ) {
        prop_assert!(validate(&selector).is_ok());
    }

    #[test]
    fn validate_rejects_unknown_kinds_missing_colon_and_overlong_names(
        bad_kind in "[a-z]{1,12}",
        valid_kind in arb_valid_kind(),
        valid_name in arb_valid_name(),
        extra_len in 1usize..=32usize,
    ) {
        prop_assume!(!VALID_KINDS.contains(&bad_kind.as_str()));

        // Hoist format! out of prop_assert!: format_args! cannot capture
        // variables when expanded from a macro. validate(&str) at
        // dht/directory.rs:34.
        let bad_kind_selector = format!("{bad_kind}:{valid_name}");
        prop_assert!(validate(&bad_kind_selector).is_err());
        prop_assert!(validate(&valid_name).is_err());
        let empty_name_selector = format!("{valid_kind}:");
        prop_assert!(validate(&empty_name_selector).is_err());

        let overlong = "a".repeat(64 + extra_len);
        let overlong_selector = format!("{valid_kind}:{overlong}");
        prop_assert!(validate(&overlong_selector).is_err());
    }

    #[test]
    fn validate_rejects_uppercase_whitespace_and_punctuation_in_names(
        kind in arb_valid_kind(),
        prefix in "[a-z0-9_-]{0,16}",
        suffix in "[a-z0-9_-]{0,16}",
        bad_char in prop_oneof![
            Just('A'), Just('Z'), Just(' '), Just('/'), Just('.'), Just(':'), Just('*'), Just('?')
        ],
    ) {
        let candidate = format!("{kind}:{prefix}{bad_char}{suffix}");
        prop_assert!(validate(&candidate).is_err());
    }

    #[test]
    fn directory_new_enforces_1_to_32_count_and_selector_validity(
        valid_list in prop::collection::vec(arb_valid_selector(), 1..=32),
        extra_count in 1usize..=8usize,
        bad_name in "[A-Z]{1,8}",
    ) {
        // 1..=32 valid selectors succeed (even with duplicates).
        prop_assert!(Directory::new(valid_list.clone()).is_ok());

        // Empty list fails.
        prop_assert!(Directory::new(Vec::new()).is_err());

        // >32 selectors fail.
        let mut too_many: Vec<String> = (0..(32 + extra_count))
            .map(|i| format!("room:svc-{i}"))
            .collect();
        prop_assert!(Directory::new(too_many.clone()).is_err());
        too_many.clear();

        // Any invalid selector in a 1..=32 list fails.
        let mut poisoned = vec![format!("room:{bad_name}")];
        if let Some(first) = valid_list.first() {
            poisoned.push(first.clone());
        }
        prop_assert!(Directory::new(poisoned).is_err());
    }

    #[test]
    fn directory_constants_match_contract(_dummy in 0u8..1u8) {
        prop_assert_eq!(ALPN, b"/id/public-services/1");
        prop_assert_eq!(MAX_PEERS, 32);
    }
}
