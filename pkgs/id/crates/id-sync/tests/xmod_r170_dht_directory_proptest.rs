//! Property-based tests for `id_sync::dht::directory` (`validate`, `Directory::new`,
//! `RoomListing::retain_live`, `Hint`/`RoomListing` JSON serialization, `custom_relay`
//! origin validation, and `ALPN`/`MAX_PEERS` constants).
//!
//! Refs #4406.

use id_sync::dht::directory::{
    ALPN, Directory, Hint, MAX_PEERS, RoomListing, custom_relay, validate,
};
use iroh::{Endpoint, RelayUrl, endpoint::presets};
use proptest::prelude::*;

const VALID_KINDS: [&str; 6] = ["room", "server", "peer", "presence", "board", "replay"];

fn arb_valid_kind() -> impl Strategy<Value = &'static str> {
    prop::sample::select(&VALID_KINDS[..])
}

proptest! {
    #[test]
    fn validate_accepts_all_valid_kinds_and_names(
        kind in arb_valid_kind(),
        name in "[a-z0-9_-]{1,64}",
    ) {
        let selector = format!("{kind}:{name}");
        prop_assert!(validate(&selector).is_ok());
    }

    #[test]
    fn validate_rejects_unknown_kinds_missing_colon_uppercase_and_oversized_names(
        bad_kind in "[a-z]{1,16}".prop_filter(
            "must not be a valid kind",
            |k| !VALID_KINDS.contains(&k.as_str()),
        ),
        name in "[a-z0-9_-]{1,32}",
        upper in "[A-Z]{1,8}",
        extra_len in 65_usize..96_usize,
    ) {
        let bad_kind_name = format!("{bad_kind}:{name}");
        prop_assert!(validate(&bad_kind_name).is_err());
        prop_assert!(validate(&name).is_err());
        prop_assert!(validate("room:").is_err());
        let upper_name = format!("room:{name}{upper}");
        prop_assert!(validate(&upper_name).is_err());
        let oversized = "a".repeat(extra_len);
        let oversized_name = format!("room:{oversized}");
        prop_assert!(validate(&oversized_name).is_err());
    }

    #[test]
    fn directory_new_enforces_size_bounds_and_validates_all_entries(
        count in 1_usize..=32_usize,
        bad_idx in 0_usize..32_usize,
    ) {
        prop_assert!(Directory::new(Vec::new()).is_err());

        let valid_list: Vec<String> = (0..count).map(|i| format!("room:svc-{i}")).collect();
        let dir = Directory::new(valid_list.clone());
        prop_assert!(dir.is_ok());

        let over_limit: Vec<String> = (0..33_usize).map(|i| format!("room:svc-{i}")).collect();
        prop_assert!(Directory::new(over_limit).is_err());

        let mut poisoned = valid_list;
        let idx = bad_idx % poisoned.len();
        poisoned[idx] = "private:bad".to_owned();
        prop_assert!(Directory::new(poisoned).is_err());
    }

    #[test]
    fn room_listing_retain_live_prunes_strictly_at_or_below_cutoff(
        at in 0_u64..10_000_u64,
        room_exp in 0_u64..20_000_u64,
        service_exps in prop::collection::vec(0_u64..20_000_u64, 0..16),
    ) {
        let services: Vec<Hint> = service_exps
            .iter()
            .enumerate()
            .map(|(i, &exp)| Hint {
                endpoint: format!("ep-{i}"),
                service: format!("presence:r-{i}"),
                expires_at: exp,
            })
            .collect();
        let expected_kept: Vec<u64> = service_exps.iter().copied().filter(|&e| e > at).collect();

        let mut listing = RoomListing {
            room: Hint {
                endpoint: "ep-room".to_owned(),
                service: "room:main".to_owned(),
                expires_at: room_exp,
            },
            services,
        };
        let room_live = listing.retain_live(at);
        prop_assert_eq!(room_live, room_exp > at);

        let actual_kept: Vec<u64> = listing.services.iter().map(|h| h.expires_at).collect();
        prop_assert_eq!(actual_kept, expected_kept);
    }

    #[test]
    fn room_listing_json_flattens_room_hint_fields(
        endpoint in "[a-z0-9]{4,16}",
        name in "[a-z0-9_-]{1,16}",
        room_exp in any::<u64>(),
        svc_count in 0_usize..6_usize,
    ) {
        let services: Vec<Hint> = (0..svc_count)
            .map(|i| Hint {
                endpoint: endpoint.clone(),
                service: format!("board:{name}-{i}"),
                expires_at: room_exp,
            })
            .collect();
        let listing = RoomListing {
            room: Hint {
                endpoint: endpoint.clone(),
                service: format!("room:{name}"),
                expires_at: room_exp,
            },
            services,
        };
        let val = serde_json::to_value(&listing)
            .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
        let obj = val
            .as_object()
            .ok_or_else(|| TestCaseError::fail("expected JSON object"))?;
        prop_assert_eq!(
            obj.get("endpoint").and_then(serde_json::Value::as_str),
            Some(endpoint.as_str())
        );
        let expected_service = format!("room:{name}");
        prop_assert_eq!(
            obj.get("service").and_then(serde_json::Value::as_str),
            Some(expected_service.as_str())
        );
        prop_assert_eq!(
            obj.get("expires_at").and_then(serde_json::Value::as_u64),
            Some(room_exp)
        );
        let svc_arr = obj
            .get("services")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| TestCaseError::fail("expected services array"))?;
        prop_assert_eq!(svc_arr.len(), svc_count);
    }

    #[test]
    fn custom_relay_accepts_bare_https_and_rejects_non_origin_urls(
        host in "[a-z]{3,12}",
        path_seg in "[a-z]{2,8}",
        query_val in "[a-z0-9]{1,8}",
    ) {
        let ok_url: RelayUrl = format!("https://{host}.example.com/")
            .parse()
            .map_err(|err| TestCaseError::fail(format!("RelayUrl parse failed: {err}")))?;
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &ok_url).is_ok());

        for bad in [
            format!("http://{host}.example.com/"),
            format!("https://{host}.example.com/{path_seg}"),
            format!("https://{host}.example.com/?k={query_val}"),
            format!("https://user:pass@{host}.example.com/"),
        ] {
            if let Ok(bad_url) = bad.parse::<RelayUrl>() {
                prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &bad_url).is_err());
            }
        }
    }
}

#[test]
fn dht_directory_constants_match_contract() {
    assert_eq!(ALPN, b"/id/public-services/1");
    assert_eq!(MAX_PEERS, 32);
}
