#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit suite for `id_sync::dht::directory`.
//!
//! Covers selector validation boundaries, `Directory::new` cardinality and
//! allowlist validation, `RoomListing::retain_live` monotonicity/idempotence,
//! JSON flattening of `RoomListing`, and `custom_relay` bare-HTTPS enforcement.

use id_sync::dht::directory::{
    ALPN, Announcements, Directory, Hint, MAX_PEERS, RoomListing, custom_relay, validate,
};
use iroh::{Endpoint, RelayUrl, endpoint::presets};
use proptest::prelude::*;

fn valid_kind() -> impl Strategy<Value = &'static str> {
    prop::sample::select(&["room", "server", "peer", "presence", "board", "replay"][..])
}

fn valid_name() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,64}"
}

fn valid_selector() -> impl Strategy<Value = String> {
    (valid_kind(), valid_name()).prop_map(|(k, n)| format!("{k}:{n}"))
}

fn host_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,12}[a-z0-9]"
}

fn path_segment() -> impl Strategy<Value = String> {
    "[a-z0-9]{1,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn validate_accepts_canonical_selectors_and_rejects_boundaries(
        kind in valid_kind(),
        name in valid_name(),
        overlong_tail in "[a-z0-9_-]{1,16}",
        bad_kind in "[a-z]{1,10}".prop_filter("must not be a known service kind", |k| {
            !matches!(k.as_str(), "room" | "server" | "peer" | "presence" | "board" | "replay")
        }),
    ) {
        let valid = format!("{kind}:{name}");
        prop_assert!(validate(&valid).is_ok());

        // Empty name and missing colon must fail.
        prop_assert!(validate(&format!("{kind}:")).is_err(), "empty name must fail");
        prop_assert!(validate(&name).is_err());

        // Names longer than 64 bytes must fail.
        let mut overlong = name.clone();
        while overlong.len() <= 64 {
            overlong.push_str(&overlong_tail);
        }
        prop_assert!(validate(&format!("{kind}:{overlong}")).is_err(), "overlong name must fail");

        // Uppercase characters and unknown kinds must fail.
        let upper = format!("{kind}:A{name}");
        prop_assert!(validate(&upper).is_err());
        prop_assert!(validate(&format!("{bad_kind}:{name}")).is_err(), "unknown kind must fail");
    }

    #[test]
    fn directory_new_enforces_cardinality_and_selector_validity(
        services in prop::collection::vec(valid_selector(), 1..=32),
        extra in prop::collection::vec(valid_selector(), 1..=8),
        bad_idx in 0usize..32,
    ) {
        // Empty list is always rejected.
        prop_assert!(Directory::new(Vec::new()).is_err());

        // 1..=32 valid selectors (including duplicates) succeed and support Debug.
        let dir = Directory::new(services.clone());
        prop_assert!(dir.is_ok());
        if let Ok(d) = dir {
            prop_assert!(!format!("{d:?}").is_empty(), "Debug output must be non-empty");
        }

        // More than 32 entries is always rejected, even when duplicating valid selectors.
        let mut too_many = Vec::with_capacity(32 + extra.len());
        while too_many.len() < 32 {
            too_many.push(services[too_many.len() % services.len()].clone());
        }
        too_many.extend(extra);
        prop_assert!(too_many.len() > 32);
        prop_assert!(Directory::new(too_many).is_err());

        // Corrupting any single entry rejects the entire Directory.
        let mut poisoned = services;
        let idx = bad_idx % poisoned.len();
        poisoned[idx] = "room:INVALID/PATH".to_owned();
        prop_assert!(Directory::new(poisoned).is_err());
    }

    #[test]
    fn room_listing_retain_live_is_strict_monotonic_and_idempotent(
        room_exp in any::<u64>(),
        service_exps in prop::collection::vec(any::<u64>(), 0..=24),
        at_a in any::<u64>(),
        at_b in any::<u64>(),
    ) {
        let make_listing = || RoomListing {
            room: Hint {
                endpoint: "endpoint-a".to_owned(),
                service: "room:alpha".to_owned(),
                expires_at: room_exp,
            },
            services: service_exps
                .iter()
                .enumerate()
                .map(|(i, &exp)| Hint {
                    endpoint: "endpoint-a".to_owned(),
                    service: format!("presence:svc-{i}"),
                    expires_at: exp,
                })
                .collect(),
        };

        let lo = at_a.min(at_b);
        let hi = at_a.max(at_b);

        let mut listing = make_listing();
        let expected_lo: Vec<u64> = service_exps.iter().copied().filter(|&e| e > lo).collect();
        let live_lo = listing.retain_live(lo);
        prop_assert_eq!(live_lo, room_exp > lo);
        let actual_lo: Vec<u64> = listing.services.iter().map(|h| h.expires_at).collect();
        prop_assert_eq!(actual_lo, expected_lo);

        // Idempotence at the same timestamp.
        let count_lo = listing.services.len();
        prop_assert_eq!(listing.retain_live(lo), live_lo);
        prop_assert_eq!(listing.services.len(), count_lo);

        // Monotonicity at hi >= lo.
        let live_hi = listing.retain_live(hi);
        prop_assert_eq!(live_hi, room_exp > hi);
        prop_assert!(listing.services.len() <= count_lo);
        prop_assert!(listing.services.iter().all(|h| h.expires_at > hi));

        // At u64::MAX nothing can have expires_at > u64::MAX.
        prop_assert!(!listing.retain_live(u64::MAX));
        prop_assert!(listing.services.is_empty());
    }

    #[test]
    fn room_listing_json_flattens_room_hint_fields(
        endpoint in "[a-z0-9]{4,16}",
        name in valid_name(),
        room_exp in any::<u64>(),
        svc_exps in prop::collection::vec(any::<u64>(), 0..=8),
    ) {
        let room_service = format!("room:{name}");
        let listing = RoomListing {
            room: Hint {
                endpoint: endpoint.clone(),
                service: room_service.clone(),
                expires_at: room_exp,
            },
            services: svc_exps
                .iter()
                .enumerate()
                .map(|(i, &exp)| Hint {
                    endpoint: endpoint.clone(),
                    service: format!("board:b{i}"),
                    expires_at: exp,
                })
                .collect(),
        };

        let val = serde_json::to_value(&listing).unwrap();
        let obj = val.as_object().unwrap();
        prop_assert_eq!(obj.get("endpoint").and_then(|v| v.as_str()), Some(endpoint.as_str()));
        prop_assert_eq!(obj.get("service").and_then(|v| v.as_str()), Some(room_service.as_str()));
        prop_assert_eq!(obj.get("expires_at").and_then(|v| v.as_u64()), Some(room_exp));
        let arr = obj.get("services").and_then(|v| v.as_array()).unwrap();
        prop_assert_eq!(arr.len(), svc_exps.len());
    }

    #[test]
    fn custom_relay_accepts_bare_https_and_rejects_non_bare_origins(
        label in host_label(),
        seg in path_segment(),
    ) {
        let ok_url: RelayUrl = format!("https://{label}.example.com/").parse().unwrap();
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &ok_url).is_ok());

        for bad in [
            format!("http://{label}.example.com/"),
            format!("https://{label}.example.com/{seg}"),
            format!("https://{label}.example.com/?k={seg}"),
            format!("https://{label}.example.com/#{seg}"),
            format!("https://user:pass@{label}.example.com/"),
        ] {
            if let Ok(relay) = bad.parse::<RelayUrl>() {
                prop_assert!(
                    custom_relay(Endpoint::builder(presets::Minimal), &relay).is_err(),
                    "expected custom_relay to reject {bad}"
                );
            }
        }
    }
}

#[test]
fn directory_constants_and_announcements_default_debug() {
    assert_eq!(ALPN, b"/id/public-services/1");
    assert_eq!(MAX_PEERS, 32);
    let guard = Announcements::default();
    assert!(!format!("{guard:?}").is_empty());
}
