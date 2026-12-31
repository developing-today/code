//! Property-based tests for `id_sync::dht::directory` (Run 210 audit, Refs #4406 #18519).

#![forbid(unsafe_code)]

use id_sync::dht::directory::{ALPN, Directory, Hint, MAX_PEERS, RoomListing, validate};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

const VALID_KINDS: [&str; 6] = ["room", "server", "peer", "presence", "board", "replay"];

fn arb_valid_kind() -> impl Strategy<Value = &'static str> {
    prop::sample::select(&VALID_KINDS[..])
}

fn arb_valid_name() -> impl Strategy<Value = String> {
    match proptest::string::string_regex("[a-z0-9_-]{1,64}") {
        Ok(s) => s.boxed(),
        Err(_) => Just("alpha".to_owned()).boxed(),
    }
}

fn arb_valid_selector() -> impl Strategy<Value = String> {
    (arb_valid_kind(), arb_valid_name()).prop_map(|(kind, name)| format!("{kind}:{name}"))
}

fn arb_hint_spec() -> impl Strategy<Value = (String, String, u64)> {
    (
        match proptest::string::string_regex("[a-f0-9]{8,16}") {
            Ok(s) => s.boxed(),
            Err(_) => Just("deadbeef".to_owned()).boxed(),
        },
        arb_valid_selector(),
        any::<u64>(),
    )
}

#[test]
fn constants_match_protocol_bounds() {
    assert_eq!(ALPN, b"/id/public-services/1");
    assert_eq!(MAX_PEERS, 32);
}

proptest! {
    #[test]
    fn validate_accepts_all_spec_valid_selectors(selector in arb_valid_selector()) {
        prop_assert!(validate(&selector).is_ok());
        prop_assert!(selector.len() <= 80);
    }

    #[test]
    fn validate_rejects_unknown_kinds(
        kind in "[a-z]{1,12}".prop_filter("not a valid kind", |k| !VALID_KINDS.contains(&k.as_str())),
        name in arb_valid_name(),
    ) {
        let selector = format!("{kind}:{name}");
        prop_assert!(validate(&selector).is_err());
    }

    #[test]
    fn validate_rejects_empty_or_overlong_names(
        kind in arb_valid_kind(),
        extra_len in 65_usize..96_usize,
    ) {
        let empty = format!("{kind}:");
        prop_assert!(validate(&empty).is_err());

        let too_long = format!("{kind}:{}", "a".repeat(extra_len));
        prop_assert!(validate(&too_long).is_err());
    }

    #[test]
    fn validate_rejects_uppercase_whitespace_and_delimiters(
        kind in arb_valid_kind(),
        prefix in "[a-z0-9]{0,8}",
        bad in prop::sample::select(&['A', 'Z', ' ', '\t', '/', ':', '*', '.', '@', '?'][..]),
        suffix in "[a-z0-9]{0,8}",
    ) {
        let selector = format!("{kind}:{prefix}{bad}{suffix}");
        prop_assert!(validate(&selector).is_err());
    }

    #[test]
    fn validate_rejects_selectors_without_colon(raw in "[a-z0-9_-]{0,40}") {
        prop_assert!(validate(&raw).is_err());
    }

    #[test]
    fn directory_new_accepts_1_to_32_valid_selectors(
        services in prop::collection::vec(arb_valid_selector(), 1..=32),
    ) {
        let res = Directory::new(services);
        prop_assert!(res.is_ok());
        if let Ok(dir) = res {
            let dbg = format!("{dir:?}");
            prop_assert!(dbg.contains("Directory"));
        }
    }

    #[test]
    fn directory_new_rejects_empty_or_over_32_selectors(
        services in prop::collection::vec(arb_valid_selector(), 33..=40),
    ) {
        prop_assert!(Directory::new(Vec::new()).is_err());
        prop_assert!(Directory::new(services).is_err());
    }

    #[test]
    fn directory_new_rejects_batch_with_any_invalid_selector(
        mut services in prop::collection::vec(arb_valid_selector(), 0..=31),
        pos_seed in any::<usize>(),
    ) {
        let idx = pos_seed % (services.len() + 1);
        services.insert(idx, "invalid:Bad Name".to_owned());
        prop_assert!(Directory::new(services).is_err());
    }

    #[test]
    fn room_listing_retain_live_enforces_strict_expiry_and_is_idempotent(
        (room_ep, room_svc, room_exp) in arb_hint_spec(),
        svc_specs in prop::collection::vec(arb_hint_spec(), 0..=12),
        at in any::<u64>(),
    ) {
        let expected_room_live = room_exp > at;
        let expected_live_services: Vec<(String, String, u64)> = svc_specs
            .iter()
            .filter(|(_, _, exp)| *exp > at)
            .cloned()
            .collect();

        let mut listing = RoomListing {
            room: Hint {
                endpoint: room_ep.clone(),
                service: room_svc.clone(),
                expires_at: room_exp,
            },
            services: svc_specs
                .into_iter()
                .map(|(endpoint, service, expires_at)| Hint {
                    endpoint,
                    service,
                    expires_at,
                })
                .collect(),
        };

        let first = listing.retain_live(at);
        prop_assert_eq!(first, expected_room_live);
        prop_assert_eq!(listing.services.len(), expected_live_services.len());
        for (actual, (ep, svc, exp)) in listing.services.iter().zip(expected_live_services.iter()) {
            prop_assert_eq!(&actual.endpoint, ep);
            prop_assert_eq!(&actual.service, svc);
            prop_assert_eq!(actual.expires_at, *exp);
            prop_assert!(actual.expires_at > at);
        }

        // Idempotence at the same timestamp.
        let count_after_first = listing.services.len();
        let second = listing.retain_live(at);
        prop_assert_eq!(second, expected_room_live);
        prop_assert_eq!(listing.services.len(), count_after_first);

        // Monotonicity at u64::MAX prunes everything since expires_at > u64::MAX is impossible.
        let at_max = listing.retain_live(u64::MAX);
        prop_assert!(!at_max);
        prop_assert!(listing.services.is_empty());
    }

    #[test]
    fn room_listing_serializes_flattened_room_hint_fields(
        (room_ep, room_svc, room_exp) in arb_hint_spec(),
        svc_specs in prop::collection::vec(arb_hint_spec(), 0..=4),
    ) {
        let svc_count = svc_specs.len();
        let listing = RoomListing {
            room: Hint {
                endpoint: room_ep.clone(),
                service: room_svc.clone(),
                expires_at: room_exp,
            },
            services: svc_specs
                .into_iter()
                .map(|(endpoint, service, expires_at)| Hint {
                    endpoint,
                    service,
                    expires_at,
                })
                .collect(),
        };

        let Ok(value) = serde_json::to_value(&listing) else {
            return Err(TestCaseError::fail("RoomListing serialization failed"));
        };
        let Some(obj) = value.as_object() else {
            return Err(TestCaseError::fail("RoomListing must serialize to a JSON object"));
        };
        prop_assert_eq!(obj.get("endpoint").and_then(serde_json::Value::as_str), Some(room_ep.as_str()));
        prop_assert_eq!(obj.get("service").and_then(serde_json::Value::as_str), Some(room_svc.as_str()));
        prop_assert_eq!(obj.get("expires_at").and_then(serde_json::Value::as_u64), Some(room_exp));
        let Some(arr) = obj.get("services").and_then(serde_json::Value::as_array) else {
            return Err(TestCaseError::fail("RoomListing.services must serialize to an array"));
        };
        prop_assert_eq!(arr.len(), svc_count);
    }
}
