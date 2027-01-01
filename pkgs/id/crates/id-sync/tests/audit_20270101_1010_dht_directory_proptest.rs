//! Property-based tests for `id_sync::dht::directory` (`validate`, `Directory`,
//! `Hint`, `RoomListing::retain_live`, and protocol contract constants).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_sync::dht::directory::{ALPN, Directory, Hint, MAX_PEERS, RoomListing, validate};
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

fn arb_valid_selector() -> impl Strategy<Value = String> {
    (arb_valid_kind(), arb_valid_name()).prop_map(|(k, n)| format!("{k}:{n}"))
}

#[test]
fn directory_protocol_constants_and_cardinality_bounds() {
    assert_eq!(ALPN, b"/id/public-services/1");
    assert_eq!(MAX_PEERS, 32);

    assert!(Directory::new(Vec::new()).is_err());

    let max_valid: Vec<String> = (0..32).map(|i| format!("room:public-{i}")).collect();
    assert!(Directory::new(max_valid).is_ok());

    let over_max: Vec<String> = (0..33).map(|i| format!("room:public-{i}")).collect();
    assert!(Directory::new(over_max).is_err());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn validate_accepts_all_canonical_selectors(
        kind in arb_valid_kind(),
        name in arb_valid_name(),
    ) {
        let selector = format!("{kind}:{name}");
        prop_assert!(validate(&selector).is_ok());
    }

    #[test]
    fn validate_rejects_invalid_kinds_lengths_and_characters(
        valid_kind in arb_valid_kind(),
        valid_name in arb_valid_name(),
        bad_kind in "[a-z]{1,12}".prop_filter("must not be a known kind", |k| {
            !matches!(k.as_str(), "room" | "server" | "peer" | "presence" | "board" | "replay")
        }),
        extra_len in 65usize..=96usize,
        bad_char in prop_oneof![
            Just('A'),
            Just('Z'),
            Just(' '),
            Just('/'),
            Just('*'),
            Just(':'),
            Just('.'),
            Just('\n'),
        ],
    ) {
        // Unknown kind
        let unknown_kind = format!("{bad_kind}:{valid_name}");
        prop_assert!(validate(&unknown_kind).is_err());
        // Missing colon
        prop_assert!(validate(&valid_name).is_err());
        // Empty name
        let empty_name = format!("{valid_kind}:");
        prop_assert!(validate(&empty_name).is_err());
        // Over-length name (> 64 bytes)
        let over_length = format!("{valid_kind}:{}", "a".repeat(extra_len));
        prop_assert!(validate(&over_length).is_err());
        // Disallowed character in name
        let bad_character = format!("{valid_kind}:a{bad_char}b");
        prop_assert!(validate(&bad_character).is_err());
    }

    #[test]
    fn directory_new_accepts_1_to_32_valid_and_rejects_any_invalid_member(
        selectors in prop::collection::vec(arb_valid_selector(), 1..=32),
        bad_pos in 0usize..32usize,
    ) {
        prop_assert!(Directory::new(selectors.clone()).is_ok());

        let mut tainted = selectors;
        let idx = bad_pos % tainted.len();
        tainted[idx] = "invalid_kind:bad*name".to_owned();
        prop_assert!(Directory::new(tainted).is_err());
    }

    #[test]
    fn room_listing_retain_live_enforces_strict_greater_than_boundary(
        at in 0u64..1_000_000u64,
        room_exp in 0u64..1_000_000u64,
        service_exps in prop::collection::vec(0u64..1_000_000u64, 0..=16),
    ) {
        let mut listing = RoomListing {
            room: Hint {
                endpoint: "endpoint-root".to_owned(),
                service: "room:lobby".to_owned(),
                expires_at: room_exp,
            },
            services: service_exps
                .iter()
                .enumerate()
                .map(|(i, exp)| Hint {
                    endpoint: format!("ep-{i}"),
                    service: format!("presence:svc-{i}"),
                    expires_at: *exp,
                })
                .collect(),
        };

        let expected_services: Vec<u64> = service_exps
            .iter()
            .copied()
            .filter(|exp| *exp > at)
            .collect();

        let room_live = listing.retain_live(at);
        prop_assert_eq!(room_live, room_exp > at);

        let actual_services: Vec<u64> = listing.services.iter().map(|h| h.expires_at).collect();
        prop_assert_eq!(actual_services, expected_services);

        // Exact boundary at == room_exp must report false (expired).
        let mut exact_boundary = RoomListing {
            room: Hint {
                endpoint: "ep".to_owned(),
                service: "room:edge".to_owned(),
                expires_at: at,
            },
            services: vec![Hint {
                endpoint: "ep".to_owned(),
                service: "board:edge".to_owned(),
                expires_at: at,
            }],
        };
        prop_assert!(!exact_boundary.retain_live(at));
        prop_assert!(exact_boundary.services.is_empty());
    }

    #[test]
    fn room_listing_json_flattens_room_hint_fields(
        endpoint in "[a-z0-9]{4,24}",
        selector in arb_valid_selector(),
        expires_at in any::<u64>(),
    ) {
        let listing = RoomListing {
            room: Hint {
                endpoint: endpoint.clone(),
                service: selector.clone(),
                expires_at,
            },
            services: Vec::new(),
        };
        let value = serde_json::to_value(&listing)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let obj = value
            .as_object()
            .ok_or_else(|| TestCaseError::fail("expected JSON object"))?;
        prop_assert_eq!(obj.get("endpoint").and_then(|v| v.as_str()), Some(endpoint.as_str()));
        prop_assert_eq!(obj.get("service").and_then(|v| v.as_str()), Some(selector.as_str()));
        prop_assert_eq!(obj.get("expires_at").and_then(|v| v.as_u64()), Some(expires_at));
        prop_assert!(obj.get("services").and_then(|v| v.as_array()).is_some_and(Vec::is_empty));
    }
}
