#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::dht::directory` (Run 75, seed `f15c864a9f6ebde6`).

use id_sync::dht::directory::{ALPN, Directory, Hint, MAX_PEERS, RoomListing, custom_relay, validate};
use iroh::{Endpoint, RelayUrl, endpoint::presets};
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

fn valid_selector() -> impl Strategy<Value = String> {
    (valid_kind(), valid_name()).prop_map(|(k, n)| format!("{k}:{n}"))
}

fn arb_hint() -> impl Strategy<Value = Hint> {
    (
        "[a-f0-9]{8,16}",
        valid_selector(),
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
    fn validate_accepts_all_valid_kinds_and_names(selector in valid_selector()) {
        prop_assert!(validate(&selector).is_ok());
    }

    #[test]
    fn validate_rejects_unknown_kind(
        kind in "[a-z]{1,12}".prop_filter("not a known kind", |k| {
            !matches!(k.as_str(), "room" | "server" | "peer" | "presence" | "board" | "replay")
        }),
        name in valid_name(),
    ) {
        let selector = format!("{kind}:{name}");
        prop_assert!(validate(&selector).is_err());
    }

    #[test]
    fn validate_rejects_empty_or_overlong_names(
        kind in valid_kind(),
        extra in 1usize..32usize,
    ) {
        let kind_only = format!("{kind}:");
        prop_assert!(validate(&kind_only).is_err());
        let overlong = "a".repeat(64 + extra);
        let kind_overlong = format!("{kind}:{overlong}");
        prop_assert!(validate(&kind_overlong).is_err());
    }

    #[test]
    fn validate_rejects_uppercase_or_disallowed_chars(
        kind in valid_kind(),
        prefix in "[a-z0-9_-]{0,16}",
        bad in prop_oneof![Just('A'), Just('Z'), Just('/'), Just(' '), Just('.'), Just(':'), Just('*')],
        suffix in "[a-z0-9_-]{0,16}",
    ) {
        let selector = format!("{kind}:{prefix}{bad}{suffix}");
        prop_assert!(validate(&selector).is_err());
    }

    #[test]
    fn validate_rejects_missing_colon(raw in "[a-z0-9_-]{0,64}") {
        prop_assert!(validate(&raw).is_err());
    }

    #[test]
    fn directory_new_bounds_and_validation(
        services in prop::collection::vec(valid_selector(), 1..=32),
    ) {
        let dir = Directory::new(services);
        prop_assert!(dir.is_ok());
    }

    #[test]
    fn directory_new_rejects_empty_or_over_32(extra in 1usize..10usize) {
        prop_assert!(Directory::new(Vec::new()).is_err());
        let too_many: Vec<String> = (0..(32 + extra)).map(|i| format!("room:r{i}")).collect();
        prop_assert!(Directory::new(too_many).is_err());
    }

    #[test]
    fn directory_new_rejects_any_invalid_member(
        prefix in prop::collection::vec(valid_selector(), 0..=5),
        suffix in prop::collection::vec(valid_selector(), 0..=5),
    ) {
        let mut all = prefix;
        all.push("room:INVALID_UPPER".to_owned());
        all.extend(suffix);
        prop_assert!(Directory::new(all).is_err());
    }

    #[test]
    fn room_listing_retain_live_is_monotone_idempotent_and_order_preserving(
        room in arb_hint(),
        services in prop::collection::vec(arb_hint(), 0..=16),
        t1 in any::<u64>(),
        t2 in any::<u64>(),
    ) {
        let (early, late) = if t1 <= t2 { (t1, t2) } else { (t2, t1) };
        let expected_early: Vec<u64> = services
            .iter()
            .filter(|h| h.expires_at > early)
            .map(|h| h.expires_at)
            .collect();

        let mut listing = RoomListing {
            room: Hint {
                endpoint: room.endpoint.clone(),
                service: room.service.clone(),
                expires_at: room.expires_at,
            },
            services: services
                .iter()
                .map(|h| Hint {
                    endpoint: h.endpoint.clone(),
                    service: h.service.clone(),
                    expires_at: h.expires_at,
                })
                .collect(),
        };

        let live_early = listing.retain_live(early);
        prop_assert_eq!(live_early, room.expires_at > early);
        let actual_early: Vec<u64> = listing.services.iter().map(|h| h.expires_at).collect();
        prop_assert_eq!(&actual_early, &expected_early);

        // Idempotent at the same timestamp.
        let live_early_again = listing.retain_live(early);
        prop_assert_eq!(live_early_again, live_early);
        prop_assert_eq!(listing.services.len(), expected_early.len());

        // Monotone at a later timestamp.
        let live_late = listing.retain_live(late);
        prop_assert_eq!(live_late, room.expires_at > late);
        prop_assert!(listing.services.len() <= expected_early.len());
        prop_assert!(listing.services.iter().all(|h| h.expires_at > late));

        // Boundary: at u64::MAX nothing can satisfy expires_at > u64::MAX.
        prop_assert!(!listing.retain_live(u64::MAX));
        prop_assert!(listing.services.is_empty());
    }

    #[test]
    fn room_listing_json_flattens_room_and_preserves_services(
        room in arb_hint(),
        services in prop::collection::vec(arb_hint(), 0..=8),
    ) {
        let expected_endpoint = room.endpoint.clone();
        let expected_service = room.service.clone();
        let expected_expiry = room.expires_at;
        let expected_count = services.len();

        let listing = RoomListing { room, services };
        let value = serde_json::to_value(&listing).unwrap();
        prop_assert_eq!(value.get("endpoint").and_then(|v| v.as_str()), Some(expected_endpoint.as_str()));
        prop_assert_eq!(value.get("service").and_then(|v| v.as_str()), Some(expected_service.as_str()));
        prop_assert_eq!(value.get("expires_at").and_then(|v| v.as_u64()), Some(expected_expiry));
        let arr = value.get("services").and_then(|v| v.as_array()).unwrap();
        prop_assert_eq!(arr.len(), expected_count);
    }

    #[test]
    fn custom_relay_accepts_bare_https_and_rejects_non_bare(
        host in "[a-z][a-z0-9]{0,12}",
        path_seg in "[a-z0-9]{1,8}",
    ) {
        let bare: RelayUrl = format!("https://{host}.example.com/").parse().unwrap();
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &bare).is_ok());

        let http_url: RelayUrl = format!("http://{host}.example.com/").parse().unwrap();
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &http_url).is_err());

        let with_path: RelayUrl = format!("https://{host}.example.com/{path_seg}").parse().unwrap();
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &with_path).is_err());

        let with_query: RelayUrl = format!("https://{host}.example.com/?k={path_seg}").parse().unwrap();
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &with_query).is_err());

        let with_user: RelayUrl = format!("https://user@{host}.example.com/").parse().unwrap();
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &with_user).is_err());
    }
}

#[test]
fn directory_constants_are_stable() {
    assert_eq!(ALPN, b"/id/public-services/1");
    assert_eq!(MAX_PEERS, 32);
}
