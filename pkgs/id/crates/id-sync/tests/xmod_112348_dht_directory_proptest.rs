//! Property-based tests for `id_sync::dht::directory`.
//!
//! Covers public selector validation, `Directory::new` cardinality and
//! validation boundaries, `RoomListing::retain_live` pruning/idempotence,
//! flattened `Hint`/`RoomListing` JSON serialization, `custom_relay` URL
//! policy enforcement, and public constants (`ALPN`, `MAX_PEERS`).

use id_sync::dht::directory::{
    ALPN, Announcements, Directory, Hint, MAX_PEERS, RoomListing, custom_relay, validate,
};
use iroh::{Endpoint, RelayUrl, endpoint::presets};
use proptest::prelude::*;

const VALID_KINDS: [&str; 6] = ["room", "server", "peer", "presence", "board", "replay"];

fn valid_kind_strategy() -> impl Strategy<Value = &'static str> {
    prop::sample::select(&VALID_KINDS[..])
}

fn valid_name_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,64}"
}

fn valid_selector_strategy() -> impl Strategy<Value = String> {
    (valid_kind_strategy(), valid_name_strategy()).prop_map(|(k, n)| format!("{k}:{n}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_validate_accepts_all_valid_kinds_and_names(
        kind in valid_kind_strategy(),
        name in valid_name_strategy(),
    ) {
        let selector = format!("{kind}:{name}");
        prop_assert!(validate(&selector).is_ok());

        // Missing colon separator is always rejected.
        prop_assert!(validate(&name).is_err());

        // Empty name after valid kind is always rejected.
        let empty_name = format!("{kind}:");
        prop_assert!(validate(&empty_name).is_err());
    }

    #[test]
    fn prop_validate_rejects_oversized_uppercase_and_unknown_kind_selectors(
        kind in valid_kind_strategy(),
        oversized_tail in "[a-z0-9_-]{65,96}",
        upper_char in "[A-Z]",
        prefix in "[a-z0-9_-]{0,16}",
        bad_kind in "(private|world|admin|relay|dht|meta)",
        valid_name in valid_name_strategy(),
    ) {
        // Public constants remain anchored to the wire contract.
        prop_assert_eq!(ALPN, b"/id/public-services/1");
        prop_assert_eq!(MAX_PEERS, 32);

        // Names longer than 64 bytes are always rejected.
        let too_long = format!("{kind}:{oversized_tail}");
        prop_assert!(validate(&too_long).is_err());

        // Uppercase ASCII in the name is always rejected.
        let with_upper = format!("{kind}:{prefix}{upper_char}");
        prop_assert!(validate(&with_upper).is_err());

        // Unknown kinds are always rejected even with a valid name.
        let unknown_kind = format!("{bad_kind}:{valid_name}");
        prop_assert!(validate(&unknown_kind).is_err());

        // Extra colons or whitespace inside the name are always rejected.
        let extra_colon = format!("{kind}:{valid_name}:extra");
        prop_assert!(validate(&extra_colon).is_err());
        let with_space = format!("{kind}:{valid_name} ");
        prop_assert!(validate(&with_space).is_err());
    }

    #[test]
    fn prop_directory_new_enforces_cardinality_and_validation(
        valid_batch in prop::collection::vec(valid_selector_strategy(), 1..=32),
        overflow_extra in 1usize..=16,
        bad_kind in "(private|world|unknown)",
        bad_name in valid_name_strategy(),
    ) {
        // Empty service list is always rejected.
        prop_assert!(Directory::new(Vec::new()).is_err());

        // 1..=32 valid selectors (even with duplicates) succeed and format with Debug.
        let built = Directory::new(valid_batch.clone());
        prop_assert!(built.is_ok());
        if let Ok(dir) = built {
            let dbg = format!("{dir:?}");
            prop_assert!(dbg.contains("Directory"));
        }

        // Announcements default guard is constructible and Debug-formattable.
        let ann = Announcements::default();
        { let ann_debug = format!("{ann:?}"); prop_assert!(ann_debug.contains("Announcements")); }

        // >32 entries are rejected even if all entries are identical valid selectors.
        let mut too_many = Vec::with_capacity(32 + overflow_extra);
        let first = valid_batch[0].clone();
        for _ in 0..(32 + overflow_extra) {
            too_many.push(first.clone());
        }
        prop_assert!(Directory::new(too_many).is_err());

        // Any 1..=32 batch containing an invalid selector is rejected.
        let mut poisoned = valid_batch;
        let idx = poisoned.len() - 1;
        poisoned[idx] = format!("{bad_kind}:{bad_name}");
        prop_assert!(Directory::new(poisoned).is_err());
    }

    #[test]
    fn prop_room_listing_retain_live_prunes_strictly_gt_at_and_is_idempotent(
        room_exp in any::<u64>(),
        service_exps in prop::collection::vec(any::<u64>(), 0..=16),
        at in any::<u64>(),
        delta in 0u64..=1000,
    ) {
        let make_hint = |idx: usize, exp: u64| Hint {
            endpoint: format!("ep-{idx}"),
            service: format!("presence:room-{idx}"),
            expires_at: exp,
        };
        let mut listing = RoomListing {
            room: Hint {
                endpoint: "ep-room".to_owned(),
                service: "room:arcade".to_owned(),
                expires_at: room_exp,
            },
            services: service_exps
                .iter()
                .enumerate()
                .map(|(i, &e)| make_hint(i, e))
                .collect(),
        };

        let expected_kept: Vec<u64> = service_exps.iter().copied().filter(|&e| e > at).collect();
        let live_first = listing.retain_live(at);
        prop_assert_eq!(live_first, room_exp > at);

        let actual_kept: Vec<u64> = listing.services.iter().map(|h| h.expires_at).collect();
        prop_assert_eq!(&actual_kept, &expected_kept);
        prop_assert!(listing.services.iter().all(|h| h.expires_at > at));

        // Second call at the same timestamp is idempotent.
        let live_second = listing.retain_live(at);
        prop_assert_eq!(live_second, live_first);
        prop_assert_eq!(listing.services.len(), expected_kept.len());

        // Advancing time monotonically shrinks or preserves remaining services.
        let later = at.saturating_add(delta);
        let before_len = listing.services.len();
        let live_later = listing.retain_live(later);
        prop_assert_eq!(live_later, room_exp > later);
        prop_assert!(listing.services.len() <= before_len);
        prop_assert!(listing.services.iter().all(|h| h.expires_at > later));
    }

    #[test]
    fn prop_hint_and_room_listing_serde_json_preserves_flattened_fields(
        endpoint in "[a-z0-9]{4,24}",
        room_name in valid_name_strategy(),
        room_exp in any::<u64>(),
        svc_exps in prop::collection::vec(any::<u64>(), 0..=8),
    ) {
        let room_service = format!("room:{room_name}");
        let room_hint = Hint {
            endpoint: endpoint.clone(),
            service: room_service.clone(),
            expires_at: room_exp,
        };

        let hint_json = serde_json::to_value(&room_hint);
        prop_assert!(hint_json.is_ok());
        if let Ok(val) = hint_json {
            prop_assert_eq!(val.get("endpoint").and_then(serde_json::Value::as_str), Some(endpoint.as_str()));
            prop_assert_eq!(val.get("service").and_then(serde_json::Value::as_str), Some(room_service.as_str()));
            prop_assert_eq!(val.get("expires_at").and_then(serde_json::Value::as_u64), Some(room_exp));
        }

        let services: Vec<Hint> = svc_exps
            .iter()
            .enumerate()
            .map(|(i, &e)| Hint {
                endpoint: endpoint.clone(),
                service: format!("board:s{i}"),
                expires_at: e,
            })
            .collect();
        let listing = RoomListing {
            room: room_hint,
            services,
        };

        let listing_json = serde_json::to_value(&listing);
        prop_assert!(listing_json.is_ok());
        if let Ok(val) = listing_json {
            // #[serde(flatten)] lifts room fields to the top-level JSON object.
            prop_assert_eq!(val.get("endpoint").and_then(serde_json::Value::as_str), Some(endpoint.as_str()));
            prop_assert_eq!(val.get("service").and_then(serde_json::Value::as_str), Some(room_service.as_str()));
            prop_assert_eq!(val.get("expires_at").and_then(serde_json::Value::as_u64), Some(room_exp));
            let arr = val.get("services").and_then(serde_json::Value::as_array);
            prop_assert!(arr.is_some());
            if let Some(items) = arr {
                prop_assert_eq!(items.len(), svc_exps.len());
                for (item, &expected_exp) in items.iter().zip(svc_exps.iter()) {
                    prop_assert_eq!(
                        item.get("expires_at").and_then(serde_json::Value::as_u64),
                        Some(expected_exp)
                    );
                }
            }
        }
    }

    #[test]
    fn prop_custom_relay_accepts_bare_https_and_rejects_decorated_urls(
        label in "[a-z][a-z0-9]{0,12}",
        port in prop::option::of(1024u16..=65535),
        path_seg in "[a-z]{1,8}",
        query_val in "[a-z0-9]{1,8}",
    ) {
        let host = match port {
            Some(p) => format!("{label}.example:{p}"),
            None => format!("{label}.example"),
        };
        let bare = format!("https://{host}/");
        let parsed_bare = bare.parse::<RelayUrl>();
        prop_assert!(parsed_bare.is_ok(), "bare HTTPS URL should parse: {bare}");
        if let Ok(url) = parsed_bare {
            prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &url).is_ok());
        }

        let rejected_candidates = [
            format!("http://{host}/"),
            format!("https://{host}/{path_seg}"),
            format!("https://{host}/?q={query_val}"),
            format!("https://{host}/#{query_val}"),
            format!("https://user@{host}/"),
            format!("https://user:pass@{host}/"),
        ];
        for raw in rejected_candidates {
            if let Ok(url) = raw.parse::<RelayUrl>() {
                prop_assert!(
                    custom_relay(Endpoint::builder(presets::Minimal), &url).is_err(),
                    "expected custom_relay to reject {raw}"
                );
            }
        }
    }
}
