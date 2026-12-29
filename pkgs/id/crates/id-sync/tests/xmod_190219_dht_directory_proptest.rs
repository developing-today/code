//! Property-based tests for `id_sync::dht::directory`.
//!
//! Covers:
//! 1. `validate` acceptance of all 6 public service kinds and 1..=64-char ASCII names,
//!    and rejection of empty, overlong, uppercase, unknown-kind, and malformed selectors.
//! 2. `Directory::new` cardinality bounds (`1..=32`) and per-entry selector validation.
//! 3. `RoomListing::retain_live` strict `expires_at > at` pruning, order preservation,
//!    idempotency, and monotonicity.
//! 4. `Hint` and flattened `RoomListing` JSON serialization shape and protocol constants.
//! 5. `custom_relay` acceptance of bare HTTPS origins and rejection of HTTP, credentials,
//!    non-root paths, query strings, and fragments.

#![forbid(unsafe_code)]

use id_sync::dht::directory::{ALPN, Directory, Hint, MAX_PEERS, RoomListing, custom_relay, validate};
use iroh::{Endpoint, RelayUrl, endpoint::presets};
use proptest::prelude::*;

fn require_ok<T, E: std::fmt::Debug>(res: Result<T, E>, ctx: &str) -> Result<T, TestCaseError> {
    res.map_err(|err| TestCaseError::fail(format!("{ctx}: unexpected error {err:?}")))
}

fn arb_kind() -> impl Strategy<Value = &'static str> {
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
    (arb_kind(), arb_valid_name()).prop_map(|(k, n)| format!("{k}:{n}"))
}

fn arb_hint() -> impl Strategy<Value = Hint> {
    (
        "[a-f0-9]{8,32}",
        arb_valid_selector(),
        any::<u64>(),
    )
        .prop_map(|(endpoint, service, expires_at)| Hint {
            endpoint,
            service,
            expires_at,
        })
}

proptest! {
    #[test]
    fn prop_validate_accepts_known_kinds_and_rejects_length_case_and_separator_violations(
        kind in arb_kind(),
        name in arb_valid_name(),
        overlong_tail in "[a-z0-9]{65,80}",
        upper in "[A-Z]{1,4}",
        bad_kind in "[a-z]{1,10}",
    ) {
        let valid = format!("{kind}:{name}");
        prop_assert!(validate(&valid).is_ok());

        // Empty name, missing colon, overlong (>64) name, uppercase chars.
        prop_assert!(validate(&format!("{kind}:")).is_err(), "expected the asserted condition to hold");
        prop_assert!(validate(&name).is_err());
        prop_assert!(validate(&format!("{kind}:{overlong_tail}")).is_err(), "expected the asserted condition to hold");
        prop_assert!(validate(&format!("{kind}:{upper}")).is_err(), "expected the asserted condition to hold");

        // Forbidden separators and whitespace.
        for bad_char in [':', '/', '?', '@', ' ', '\n', '\t', '.'] {
            let malformed = format!("{kind}:{name}{bad_char}");
            prop_assert!(
                validate(&malformed).is_err(),
                "expected validate to reject {malformed:?}"
            );
        }

        if !matches!(
            bad_kind.as_str(),
            "room" | "server" | "peer" | "presence" | "board" | "replay"
        ) {
            prop_assert!(validate(&format!("{bad_kind}:{name}")).is_err(), "expected the asserted condition to hold");
        }
    }

    #[test]
    fn prop_directory_new_enforces_cardinality_and_selector_validation_boundaries(
        valid_list in prop::collection::vec(arb_valid_selector(), 1..=32),
        extra_count in 1usize..=8usize,
        bad_pos in 0usize..32usize,
    ) {
        // 0 services is always rejected.
        prop_assert!(Directory::new(Vec::new()).is_err());

        // 1..=32 valid services always succeeds.
        prop_assert!(Directory::new(valid_list.clone()).is_ok());

        // >32 services is rejected even when every selector is valid.
        let mut too_many = Vec::with_capacity(32 + extra_count);
        for i in 0..(32 + extra_count) {
            too_many.push(format!("room:svc-{i}"));
        }
        prop_assert!(Directory::new(too_many).is_err());

        // Injecting one invalid selector into a valid-length list fails construction.
        let mut poisoned = valid_list;
        let idx = bad_pos % poisoned.len();
        poisoned[idx] = "invalid_kind:bad".to_owned();
        prop_assert!(Directory::new(poisoned).is_err());
    }

    #[test]
    fn prop_room_listing_retain_live_prunes_strictly_preserves_order_and_is_idempotent(
        room in arb_hint(),
        services in prop::collection::vec(arb_hint(), 0..=16),
        at in any::<u64>(),
        delta in 0u64..10_000u64,
    ) {
        let expected_room_live = room.expires_at > at;
        let expected_services: Vec<String> = services
            .iter()
            .filter(|h| h.expires_at > at)
            .map(|h| h.service.clone())
            .collect();

        let mut listing = RoomListing { room, services };
        let live_first = listing.retain_live(at);
        prop_assert_eq!(live_first, expected_room_live);

        let actual_services: Vec<String> = listing
            .services
            .iter()
            .map(|h| h.service.clone())
            .collect();
        prop_assert_eq!(&actual_services, &expected_services);
        prop_assert!(listing.services.iter().all(|h| h.expires_at > at));

        // Idempotency at the same timestamp.
        let live_second = listing.retain_live(at);
        prop_assert_eq!(live_second, live_first);
        prop_assert_eq!(listing.services.len(), expected_services.len());

        // Monotonicity at a later timestamp.
        let later = at.saturating_add(delta);
        let prev_len = listing.services.len();
        let live_later = listing.retain_live(later);
        prop_assert!(listing.services.len() <= prev_len);
        if !live_first {
            prop_assert!(!live_later);
        }
    }

    #[test]
    fn prop_hint_and_room_listing_serde_json_structure_and_constants(
        room in arb_hint(),
        services in prop::collection::vec(arb_hint(), 0..=8),
    ) {
        prop_assert_eq!(ALPN, b"/id/public-services/1");
        prop_assert_eq!(MAX_PEERS, 32);

        let expected_endpoint = room.endpoint.clone();
        let expected_service = room.service.clone();
        let expected_expires = room.expires_at;
        let expected_svc_count = services.len();

        let listing = RoomListing { room, services };
        let val = require_ok(serde_json::to_value(&listing), "serialize RoomListing")?;
        let Some(obj) = val.as_object() else {
            return Err(TestCaseError::fail("RoomListing must serialize to JSON object"));
        };

        // `room` is #[serde(flatten)]ed into the top-level object.
        prop_assert_eq!(obj.get("endpoint").and_then(|v| v.as_str()), Some(expected_endpoint.as_str()));
        prop_assert_eq!(obj.get("service").and_then(|v| v.as_str()), Some(expected_service.as_str()));
        prop_assert_eq!(obj.get("expires_at").and_then(|v| v.as_u64()), Some(expected_expires));

        let Some(arr) = obj.get("services").and_then(|v| v.as_array()) else {
            return Err(TestCaseError::fail("RoomListing.services must be a JSON array"));
        };
        prop_assert_eq!(arr.len(), expected_svc_count);
    }

    #[test]
    fn prop_custom_relay_accepts_bare_https_origins_and_rejects_non_origin_urls(
        label in "[a-z0-9]{1,12}",
        port in 1024u16..65535u16,
        path_seg in "[a-z0-9]{1,8}",
        query_val in "[a-z0-9]{1,8}",
    ) {
        let bare = format!("https://{label}.example.com/");
        let bare_port = format!("https://{label}.example.com:{port}/");

        let bare_url: RelayUrl = require_ok(bare.parse(), "parse bare https RelayUrl")?;
        let port_url: RelayUrl = require_ok(bare_port.parse(), "parse port https RelayUrl")?;

        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &bare_url).is_ok());
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &port_url).is_ok());

        let rejected_urls = [
            format!("http://{label}.example.com/"),
            format!("https://user@{label}.example.com/"),
            format!("https://user:pass@{label}.example.com/"),
            format!("https://{label}.example.com/{path_seg}"),
            format!("https://{label}.example.com/?k={query_val}"),
            format!("https://{label}.example.com/#{query_val}"),
        ];
        for raw in rejected_urls {
            if let Ok(url) = raw.parse::<RelayUrl>() {
                prop_assert!(
                    custom_relay(Endpoint::builder(presets::Minimal), &url).is_err(),
                    "expected custom_relay to reject {raw:?}"
                );
            }
        }
    }
}
