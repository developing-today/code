//! Property-based integration tests for [`id_sync::dht::directory`] (#4406).
//!
//! Run 179 audit (`seed 3ad9b128de5e13a8`, `base_sha 0f6b7e6ea0036d27567a4cdf666f178ac83bc8b3`).
//! Verifies public topic selector validation boundaries, `Directory::new` cardinality and
//! rejection invariants, `RoomListing::retain_live` strict expiry pruning and idempotence,
//! flattened JSON serialization shape, and protocol constants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::dht::directory::{ALPN, Directory, Hint, MAX_PEERS, RoomListing, validate};
use proptest::prelude::*;

const VALID_KINDS: [&str; 6] = ["room", "server", "peer", "presence", "board", "replay"];

fn arb_valid_kind() -> impl Strategy<Value = &'static str> {
    (0_usize..6).prop_map(|idx| VALID_KINDS[idx])
}

fn arb_valid_name() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,64}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn prop_validate_accepts_valid_selectors_and_rejects_boundary_violations(
        kind in arb_valid_kind(),
        name in arb_valid_name(),
        overlong_tail in "[a-z0-9_-]{1,32}",
        bad_char in prop_oneof![
            Just('A'),
            Just('Z'),
            Just(':'),
            Just('/'),
            Just('?'),
            Just('#'),
            Just('@'),
            Just(' '),
            Just('.'),
        ],
    ) {
        let valid = format!("{kind}:{name}");
        prop_assert!(validate(&valid).is_ok());

        // Missing colon or empty name is always rejected.
        prop_assert!(validate(&name).is_err());
        let missing_name = format!("{kind}:");
        prop_assert!(validate(&missing_name).is_err());

        // Overlong name (> 64 bytes) is always rejected.
        let padded = format!("{}{overlong_tail}", "a".repeat(64));
        let padded_full = format!("{kind}:{padded}");
        prop_assert!(validate(&padded_full).is_err());

        // Injecting any uppercase or disallowed ASCII char fails validation.
        let poisoned = format!("{kind}:{bad_char}{}", &name[..name.len().min(63)]);
        prop_assert!(validate(&poisoned).is_err());
    }

    #[test]
    fn prop_validate_rejects_unknown_kinds(
        unknown_kind in "[a-z]{1,16}".prop_filter("must not be a known service kind", |k| {
            !VALID_KINDS.contains(&k.as_str())
        }),
        name in arb_valid_name(),
    ) {
        let unknown_entry = format!("{unknown_kind}:{name}");
        prop_assert!(validate(&unknown_entry).is_err());
    }

    #[test]
    fn prop_directory_new_enforces_cardinality_and_atomic_validation(
        count in 1_usize..=32,
        over_extra in 1_usize..=16,
        kind in arb_valid_kind(),
    ) {
        prop_assert!(Directory::new(Vec::new()).is_err());

        let valid_list: Vec<String> = (0..count)
            .map(|i| format!("{kind}:svc-{i}"))
            .collect();
        let dir = Directory::new(valid_list.clone()).unwrap();
        let dir_debug = format!("{dir:?}");
        prop_assert!(!dir_debug.is_empty());

        let over_list: Vec<String> = (0..(32 + over_extra))
            .map(|i| format!("{kind}:svc-{i}"))
            .collect();
        prop_assert!(Directory::new(over_list).is_err());

        // A single invalid entry anywhere in an otherwise valid list is rejected.
        let mut mixed = valid_list;
        mixed.pop();
        mixed.push("invalid_kind:bad".to_owned());
        prop_assert!(Directory::new(mixed).is_err());
    }

    #[test]
    fn prop_room_listing_retain_live_strict_boundary_and_idempotence(
        room_exp in any::<u64>(),
        svc_exps in prop::collection::vec(any::<u64>(), 0..=16),
        at in any::<u64>(),
    ) {
        let mut listing = RoomListing {
            room: Hint {
                endpoint: "endpoint-a".to_owned(),
                service: "room:arcade".to_owned(),
                expires_at: room_exp,
            },
            services: svc_exps
                .iter()
                .enumerate()
                .map(|(i, &exp)| Hint {
                    endpoint: "endpoint-a".to_owned(),
                    service: format!("board:svc-{i}"),
                    expires_at: exp,
                })
                .collect(),
        };

        let expected_kept: Vec<u64> = svc_exps.iter().copied().filter(|&e| e > at).collect();
        let first_alive = listing.retain_live(at);
        prop_assert_eq!(first_alive, room_exp > at);
        let kept_after_first: Vec<u64> = listing.services.iter().map(|h| h.expires_at).collect();
        prop_assert_eq!(kept_after_first.clone(), expected_kept);

        // Second call at the same instant is idempotent.
        let second_alive = listing.retain_live(at);
        prop_assert_eq!(second_alive, first_alive);
        let kept_after_second: Vec<u64> = listing.services.iter().map(|h| h.expires_at).collect();
        prop_assert_eq!(kept_after_second, kept_after_first);
    }

    #[test]
    fn prop_room_listing_flatten_serialization_and_constants(
        endpoint in "[a-z0-9_-]{1,32}",
        name in "[a-z0-9_-]{1,24}",
        room_exp in any::<u64>(),
        svc_exps in prop::collection::vec(any::<u64>(), 0..=6),
    ) {
        prop_assert_eq!(ALPN, b"/id/public-services/1");
        prop_assert_eq!(MAX_PEERS, 32);

        let room_selector = format!("room:{name}");
        let listing = RoomListing {
            room: Hint {
                endpoint: endpoint.clone(),
                service: room_selector.clone(),
                expires_at: room_exp,
            },
            services: svc_exps
                .iter()
                .enumerate()
                .map(|(i, &exp)| Hint {
                    endpoint: endpoint.clone(),
                    service: format!("presence:{name}-{i}"),
                    expires_at: exp,
                })
                .collect(),
        };

        let val = serde_json::to_value(&listing).unwrap();
        let obj = val.as_object().unwrap();
        prop_assert!(!obj.contains_key("room"));
        prop_assert_eq!(obj.get("endpoint").and_then(serde_json::Value::as_str), Some(endpoint.as_str()));
        prop_assert_eq!(obj.get("service").and_then(serde_json::Value::as_str), Some(room_selector.as_str()));
        prop_assert_eq!(obj.get("expires_at").and_then(serde_json::Value::as_u64), Some(room_exp));
        let services_arr = obj.get("services").and_then(serde_json::Value::as_array).unwrap();
        prop_assert_eq!(services_arr.len(), svc_exps.len());
    }
}
