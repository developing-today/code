//! Property-based tests for `id_sync::dht` and `id_sync::dht::directory`.
//!
//! Covers `DhtPolicy` constructor and membership invariants, canonical public
//! service selector validation, malformed selector rejection, and `Directory`
//! cardinality bounds.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::dht::{
    DhtPolicy,
    directory::{ALPN, Directory, MAX_PEERS, validate},
};
use proptest::prelude::*;

fn valid_kind() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("room"),
        Just("server"),
        Just("peer"),
        Just("presence"),
        Just("board"),
        Just("replay"),
    ]
}

fn valid_name() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,64}"
}

proptest! {
    #[test]
    fn dht_policy_from_worlds_deduplicates_sorts_and_sets_flags(
        worlds in prop::collection::vec("[a-z0-9_-]{1,24}", 0..24),
        probe in "[a-z0-9_-]{1,24}"
    ) {
        let unique: BTreeSet<String> = worlds.iter().cloned().collect();
        let policy = DhtPolicy::from_worlds(worlds);

        prop_assert_eq!(policy.is_off(), unique.is_empty());
        prop_assert_eq!(policy.is_on(), !unique.is_empty());
        prop_assert!(!policy.is_server_wide());
        prop_assert_eq!(policy.opted_in_count(), unique.len());

        let listed: Vec<&str> = policy.opted_in().collect();
        let expected: Vec<&str> = unique.iter().map(String::as_str).collect();
        prop_assert_eq!(listed, expected);
        prop_assert_eq!(policy.has_opted_in_world(&probe), unique.contains(&probe));
    }

    #[test]
    fn dht_policy_server_and_default_invariants(
        enabled in any::<bool>(),
        probe in "[a-z0-9_-]{1,16}"
    ) {
        let default_policy = DhtPolicy::default();
        prop_assert!(default_policy.is_off());
        prop_assert!(!default_policy.is_on());
        prop_assert!(!default_policy.is_server_wide());
        prop_assert_eq!(default_policy.opted_in_count(), 0);
        prop_assert_eq!(default_policy.opted_in().count(), 0);

        let policy = DhtPolicy::from_server(enabled);
        prop_assert_eq!(policy.is_on(), enabled);
        prop_assert_eq!(policy.is_off(), !enabled);
        prop_assert_eq!(policy.is_server_wide(), enabled);
        prop_assert_eq!(policy.opted_in_count(), 0);
        prop_assert!(!policy.has_opted_in_world(&probe));
    }

    #[test]
    fn dht_directory_validate_accepts_canonical_selectors(
        kind in valid_kind(),
        name in valid_name()
    ) {
        let selector = format!("{kind}:{name}");
        prop_assert!(validate(&selector).is_ok());
    }

    #[test]
    fn dht_directory_validate_rejects_invalid_kind_length_and_chars(
        kind in valid_kind(),
        bad_kind in "[a-z]{1,12}".prop_filter(
            "exclude valid kinds",
            |k| !matches!(k.as_str(), "room" | "server" | "peer" | "presence" | "board" | "replay")
        ),
        name in "[a-z0-9_-]{1,20}",
        extra_len in 65usize..=96usize,
        bad_char in prop_oneof![Just('A'), Just('Z'), Just('/'), Just(' '), Just('*'), Just('.'), Just(':')]
    ) {
        prop_assert!(validate(&format!("{bad_kind}:{name}")).is_err(), "bad kind must be rejected");
        prop_assert!(validate(&name).is_err());
        prop_assert!(validate(&format!("{kind}:")).is_err(), "empty name must be rejected");

        let oversized = "a".repeat(extra_len);
        prop_assert!(validate(&format!("{kind}:{oversized}")).is_err(), "oversized name must be rejected");

        let with_bad_char = format!("{kind}:{name}{bad_char}");
        prop_assert!(validate(&with_bad_char).is_err());
    }

    #[test]
    fn dht_directory_new_enforces_cardinality_and_validation(
        count in 1usize..=32usize,
        overflow in 33usize..=40usize,
        kind in valid_kind()
    ) {
        prop_assert_eq!(ALPN, b"/id/public-services/1");
        prop_assert_eq!(MAX_PEERS, 32);

        prop_assert!(Directory::new(Vec::new()).is_err());

        let valid_services: Vec<String> = (0..count).map(|i| format!("{kind}:svc-{i}")).collect();
        prop_assert!(Directory::new(valid_services).is_ok());

        let too_many: Vec<String> = (0..overflow).map(|i| format!("{kind}:svc-{i}")).collect();
        prop_assert!(Directory::new(too_many).is_err());

        let mut mixed = vec![format!("{kind}:ok-1"), "invalid-no-colon".to_owned()];
        prop_assert!(Directory::new(mixed.clone()).is_err());
        mixed.pop();
        prop_assert!(Directory::new(mixed).is_ok());
    }
}
