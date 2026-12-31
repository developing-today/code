//! Property-based audit tests for `id_sync::dht::directory`.
//!
//! Producer batch: `id-sync-audit-133928-dht-directory-v1`
//! Base SHA: `411d1a5bc8d847ac1e67d48b3bb2f652ee4b7f3a`
//! Refs #4406, Refs #25105

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::dht::directory::{
    ALPN, Directory, Hint, MAX_PEERS, RoomListing, custom_relay, validate,
};
use iroh::{Endpoint, RelayUrl, endpoint::presets};
use proptest::prelude::*;

const VALID_KINDS: &[&str] = &["room", "server", "peer", "presence", "board", "replay"];

fn arb_valid_kind() -> impl Strategy<Value = &'static str> {
    prop::sample::select(VALID_KINDS)
}

fn arb_valid_selector() -> impl Strategy<Value = String> {
    (arb_valid_kind(), "[a-z0-9_-]{1,64}").prop_map(|(k, n)| format!("{k}:{n}"))
}

#[test]
fn directory_constants_match_contract() {
    assert_eq!(ALPN, b"/id/public-services/1");
    assert_eq!(MAX_PEERS, 32);
    assert!(Directory::new(Vec::new()).is_err());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_validate_enforces_kind_length_and_ascii_charset(
        kind in arb_valid_kind(),
        name in "[a-z0-9_-]{1,64}",
        extra_tail in "[a-z0-9_-]{1,16}",
        bad_kind in "[a-z]{1,12}",
    ) {
        let valid = format!("{kind}:{name}");
        prop_assert!(validate(&valid).is_ok());

        // Missing name is rejected.
        { let candidate = format!("{kind}:"); prop_assert!(validate(&candidate).is_err()); }

        // Missing colon separator is rejected.
        prop_assert!(validate(&name).is_err());

        // Names > 64 bytes are rejected.
        let overlong = format!("{kind}:{:a<64}{extra_tail}", "");
        prop_assert!(validate(&overlong).is_err());

        // Uppercase characters in name are rejected.
        let upper = format!("{kind}:A{name}");
        prop_assert!(validate(&upper).is_err());

        // Unknown kinds are rejected.
        if !VALID_KINDS.contains(&bad_kind.as_str()) {
            { let candidate = format!("{bad_kind}:{name}"); prop_assert!(validate(&candidate).is_err()); }
        }
    }

    #[test]
    fn prop_directory_new_enforces_1_to_32_count_and_rejects_any_invalid_entry(
        valid_count in 1usize..=32,
        over_count in 33usize..=40,
        bad_idx in 0usize..32,
        selector in arb_valid_selector(),
    ) {
        let valid_list: Vec<String> = (0..valid_count)
            .map(|i| format!("room:svc-{i}"))
            .collect();
        prop_assert!(Directory::new(valid_list.clone()).is_ok());

        let over_list: Vec<String> = (0..over_count)
            .map(|i| format!("room:svc-{i}"))
            .collect();
        prop_assert!(Directory::new(over_list).is_err());

        // Replacing any single element with an invalid selector fails construction.
        let mut poisoned = valid_list;
        let idx = bad_idx % poisoned.len();
        poisoned[idx] = format!("invalid-kind:{selector}");
        prop_assert!(Directory::new(poisoned).is_err());
    }

    #[test]
    fn prop_room_listing_retain_live_prunes_expired_and_is_idempotent(
        room_exp in any::<u64>(),
        svc_exps in prop::collection::vec(any::<u64>(), 0..=12),
        cutoff in any::<u64>(),
    ) {
        let expected_live_services: Vec<u64> = svc_exps
            .iter()
            .copied()
            .filter(|&exp| exp > cutoff)
            .collect();

        let mut listing = RoomListing {
            room: Hint {
                endpoint: "endpoint-a".to_owned(),
                service: "room:lobby".to_owned(),
                expires_at: room_exp,
            },
            services: svc_exps
                .iter()
                .enumerate()
                .map(|(i, &exp)| Hint {
                    endpoint: "endpoint-a".to_owned(),
                    service: format!("presence:svc-{i}"),
                    expires_at: exp,
                })
                .collect(),
        };

        let first_live = listing.retain_live(cutoff);
        prop_assert_eq!(first_live, room_exp > cutoff);

        let retained_exps: Vec<u64> = listing.services.iter().map(|h| h.expires_at).collect();
        prop_assert_eq!(&retained_exps, &expected_live_services);

        // Second call at the same cutoff is idempotent.
        let second_live = listing.retain_live(cutoff);
        prop_assert_eq!(second_live, first_live);
        let retained_exps_again: Vec<u64> = listing.services.iter().map(|h| h.expires_at).collect();
        prop_assert_eq!(retained_exps_again, expected_live_services);
    }

    #[test]
    fn prop_custom_relay_accepts_bare_https_and_rejects_extras(
        label in "[a-z][a-z0-9-]{0,12}[a-z0-9]",
        path_seg in "[a-z]{1,8}",
        query_val in "[a-z0-9]{1,8}",
    ) {
        let bare: RelayUrl = format!("https://{label}.example.com/").parse().unwrap();
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &bare).is_ok());

        let http_url: RelayUrl = format!("http://{label}.example.com/").parse().unwrap();
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &http_url).is_err());

        let with_path: RelayUrl = format!("https://{label}.example.com/{path_seg}")
            .parse()
            .unwrap();
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &with_path).is_err());

        let with_query: RelayUrl = format!("https://{label}.example.com/?q={query_val}")
            .parse()
            .unwrap();
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &with_query).is_err());

        let with_frag: RelayUrl = format!("https://{label}.example.com/#{query_val}")
            .parse()
            .unwrap();
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &with_frag).is_err());

        let with_creds: RelayUrl = format!("https://user:pass@{label}.example.com/")
            .parse()
            .unwrap();
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &with_creds).is_err());
    }

    #[test]
    fn prop_room_listing_json_flattens_room_hint_fields(
        endpoint in "[a-z0-9]{4,16}",
        selector in arb_valid_selector(),
        room_exp in any::<u64>(),
        svc_count in 0usize..=4,
    ) {
        let services: Vec<Hint> = (0..svc_count)
            .map(|i| Hint {
                endpoint: endpoint.clone(),
                service: format!("board:b{i}"),
                expires_at: room_exp.saturating_add(i as u64),
            })
            .collect();
        let listing = RoomListing {
            room: Hint {
                endpoint: endpoint.clone(),
                service: selector.clone(),
                expires_at: room_exp,
            },
            services,
        };

        let val = serde_json::to_value(&listing).unwrap();
        prop_assert_eq!(val.get("endpoint").and_then(|v| v.as_str()), Some(endpoint.as_str()));
        prop_assert_eq!(val.get("service").and_then(|v| v.as_str()), Some(selector.as_str()));
        prop_assert_eq!(val.get("expires_at").and_then(|v| v.as_u64()), Some(room_exp));
        prop_assert_eq!(
            val.get("services").and_then(|v| v.as_array()).map(Vec::len),
            Some(svc_count)
        );
    }
}
