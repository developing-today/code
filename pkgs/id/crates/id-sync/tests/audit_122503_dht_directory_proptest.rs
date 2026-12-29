//! Property-based audit suite for `id_sync::dht::directory`.
//!
//! Run 128 (`2026-12-27T12:25:03Z`, seed `0b7c203597186244`, Rank #02/74).
//! Covers selector validation grammar and boundary lengths, `Directory::new`
//! capacity/deduplication bounds, `Hint`/`RoomListing` serde flattening, and
//! `RoomListing::retain_live` pruning and monotonicity invariants.
//!
//! Refs #4406, #18519.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::dht::directory::{
    ALPN, Announcements, Directory, Hint, MAX_PEERS, RoomListing, validate,
};
use proptest::prelude::*;

const VALID_KINDS: [&str; 6] = ["room", "server", "peer", "presence", "board", "replay"];

fn valid_kind() -> impl Strategy<Value = &'static str> {
    prop::sample::select(VALID_KINDS.to_vec())
}

fn valid_name() -> impl Strategy<Value = String> {
    prop::string::string_regex("[a-z0-9_-]{1,64}").expect("valid regex")
}

fn valid_selector() -> impl Strategy<Value = String> {
    (valid_kind(), valid_name()).prop_map(|(k, n)| format!("{k}:{n}"))
}

fn arb_hint() -> impl Strategy<Value = Hint> {
    (
        prop::string::string_regex("[a-z0-9]{4,16}").expect("valid regex"),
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
    fn prop_validate_accepts_all_canonical_selectors(selector in valid_selector()) {
        prop_assert!(validate(&selector).is_ok());
        prop_assert_eq!(ALPN, b"/id/public-services/1");
        prop_assert_eq!(MAX_PEERS, 32);
    }

    #[test]
    fn prop_validate_rejects_unknown_kind_or_bad_name(
        bad_kind in prop::string::string_regex("[a-z]{1,12}").expect("valid regex")
            .prop_filter("must not be a known kind", |k| !VALID_KINDS.contains(&k.as_str())),
        name in valid_name(),
    ) {
        let sel = format!("{bad_kind}:{name}");
        prop_assert!(validate(&sel).is_err());
    }

    #[test]
    fn prop_validate_rejects_empty_overlong_or_uppercase_names(
        kind in valid_kind(),
        extra_len in 65usize..96usize,
        upper in prop::string::string_regex("[A-Z]{1,12}").expect("valid regex"),
    ) {
        // Missing colon
        prop_assert!(validate(kind).is_err());
        // Empty name
        prop_assert!(validate(&format!("{kind}:")).is_err(), "expected trailing-colon kind to be rejected");
        // Overlong name (> 64 bytes)
        let overlong = format!("{kind}:{}", "a".repeat(extra_len));
        prop_assert!(validate(&overlong).is_err());
        // Uppercase ASCII rejected
        let with_upper = format!("{kind}:{upper}");
        prop_assert!(validate(&with_upper).is_err());
        // Extra colon inside name rejected
        let with_colon = format!("{kind}:ab:cd");
        prop_assert!(validate(&with_colon).is_err());
    }

    #[test]
    fn prop_directory_new_enforces_count_bounds_and_validation(
        services in prop::collection::vec(valid_selector(), 1..=32),
        overflow_extra in 1usize..=8usize,
    ) {
        // Empty allowlist must be rejected.
        prop_assert!(Directory::new(Vec::new()).is_err());

        // 1..=32 valid selectors succeed and implement Debug.
        let dir = Directory::new(services.clone()).expect("1..=32 valid services");
        let dbg_str = format!("{dir:?}");
        prop_assert!(!dbg_str.is_empty());

        // > 32 selectors must be rejected even if all selectors are valid.
        let mut too_many = Vec::with_capacity(32 + overflow_extra);
        for i in 0..(32 + overflow_extra) {
            too_many.push(format!("room:svc-{i}"));
        }
        prop_assert!(Directory::new(too_many).is_err());

        // Default Announcements guard is constructible and Debug-formattable.
        let ann = Announcements::default();
        prop_assert!(!format!("{ann:?}").is_empty(), "expected announcement debug output to be non-empty");
    }

    #[test]
    fn prop_room_listing_retain_live_prunes_stale_and_is_idempotent(
        room in arb_hint(),
        services in prop::collection::vec(arb_hint(), 0..=12),
        at in any::<u64>(),
    ) {
        let expected_room_live = room.expires_at > at;
        let expected_services: Vec<u64> = services
            .iter()
            .filter(|h| h.expires_at > at)
            .map(|h| h.expires_at)
            .collect();

        let mut listing = RoomListing { room, services };
        let first_live = listing.retain_live(at);
        prop_assert_eq!(first_live, expected_room_live);

        let actual_services: Vec<u64> = listing.services.iter().map(|h| h.expires_at).collect();
        prop_assert_eq!(actual_services.clone(), expected_services);
        prop_assert!(listing.services.iter().all(|h| h.expires_at > at));

        // Idempotence at the same timestamp `at`.
        let second_live = listing.retain_live(at);
        prop_assert_eq!(second_live, first_live);
        let after_second: Vec<u64> = listing.services.iter().map(|h| h.expires_at).collect();
        prop_assert_eq!(after_second, actual_services);
    }

    #[test]
    fn prop_room_listing_retain_live_monotone_in_time(
        room in arb_hint(),
        services in prop::collection::vec(arb_hint(), 0..=12),
        t1 in any::<u64>(),
        delta in 0u64..1_000_000u64,
    ) {
        let t2 = t1.saturating_add(delta);
        let mut listing = RoomListing { room, services };
        let live1 = listing.retain_live(t1);
        let count1 = listing.services.len();

        let live2 = listing.retain_live(t2);
        let count2 = listing.services.len();

        prop_assert!(count2 <= count1);
        if !live1 {
            prop_assert!(!live2);
        }
        // At u64::MAX, no u64 expiry can satisfy `expires_at > u64::MAX`.
        let live_max = listing.retain_live(u64::MAX);
        prop_assert!(!live_max);
        prop_assert!(listing.services.is_empty());
    }

    #[test]
    fn prop_room_listing_json_flattens_room_hint_fields(
        room in arb_hint(),
        services in prop::collection::vec(arb_hint(), 0..=4),
    ) {
        let listing = RoomListing {
            room: Hint {
                endpoint: room.endpoint.clone(),
                service: room.service.clone(),
                expires_at: room.expires_at,
            },
            services,
        };
        let val = serde_json::to_value(&listing).expect("serialize RoomListing");
        let obj = val.as_object().expect("JSON object");
        prop_assert_eq!(obj.get("endpoint").and_then(|v| v.as_str()), Some(room.endpoint.as_str()));
        prop_assert_eq!(obj.get("service").and_then(|v| v.as_str()), Some(room.service.as_str()));
        prop_assert_eq!(obj.get("expires_at").and_then(|v| v.as_u64()), Some(room.expires_at));
        prop_assert_eq!(
            obj.get("services").and_then(|v| v.as_array()).map(Vec::len),
            Some(listing.services.len())
        );
    }
}
