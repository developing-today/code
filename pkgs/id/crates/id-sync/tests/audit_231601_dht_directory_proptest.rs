//! Property-based tests for `id_sync::dht::directory` (Crate Audit 1A, Run 231601).
//!
//! Covers protocol constants, topic selector validation invariants across all six
//! public kinds and boundary lengths, `Directory::new` cardinality and
//! deduplication bounds, `RoomListing::retain_live` strict expiry pruning and
//! JSON flattening, and `custom_relay` bare-HTTPS origin enforcement.
//!
//! Refs #18519, #4406.

use std::str::FromStr;

use id_sync::dht::directory::{
    ALPN, Directory, Hint, MAX_PEERS, RoomListing, custom_relay, validate,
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
    (valid_kind_strategy(), valid_name_strategy())
        .prop_map(|(kind, name)| format!("{kind}:{name}"))
}

#[test]
fn dht_directory_constants_match_contract() {
    assert_eq!(ALPN, b"/id/public-services/1");
    assert_eq!(MAX_PEERS, 32);
}

#[test]
fn directory_new_rejects_empty_and_over_cap_lists() {
    assert!(Directory::new(Vec::new()).is_err());

    let at_cap: Vec<String> = (0..32).map(|i| format!("room:cap_{i}")).collect();
    assert!(Directory::new(at_cap).is_ok());

    let over_cap: Vec<String> = (0..33).map(|i| format!("room:cap_{i}")).collect();
    assert!(Directory::new(over_cap).is_err());
}

proptest! {
    #[test]
    fn validate_accepts_all_valid_kinds_and_names(
        kind in valid_kind_strategy(),
        name in valid_name_strategy(),
    ) {
        let selector = format!("{kind}:{name}");
        prop_assert!(validate(&selector).is_ok());
    }

    #[test]
    fn validate_rejects_overlong_empty_and_bad_kind_selectors(
        kind in valid_kind_strategy(),
        overlong in "[a-z0-9_-]{65,96}",
        bad_kind in "[a-z]{1,12}".prop_filter("must not be a valid kind", |k| {
            !VALID_KINDS.contains(&k.as_str())
        }),
        valid_name in valid_name_strategy(),
    ) {
        { let candidate = format!("{kind}:"); prop_assert!(validate(&candidate).is_err()); }
        { let candidate = format!("{kind}:{overlong}"); prop_assert!(validate(&candidate).is_err()); }
        { let candidate = format!("{bad_kind}:{valid_name}"); prop_assert!(validate(&candidate).is_err()); }
        prop_assert!(validate(&valid_name).is_err());
    }

    #[test]
    fn validate_rejects_uppercase_whitespace_and_path_chars(
        kind in valid_kind_strategy(),
        prefix in "[a-z0-9_-]{0,16}",
        bad_char in prop::sample::select(&['A', 'Z', ' ', '/', '\\', ':', '.', '?', '#'][..]),
        suffix in "[a-z0-9_-]{0,16}",
    ) {
        let selector = format!("{kind}:{prefix}{bad_char}{suffix}");
        prop_assert!(validate(&selector).is_err());
    }

    #[test]
    fn directory_new_accepts_valid_sets_up_to_32_and_rejects_any_invalid_member(
        services in proptest::collection::vec(valid_selector_strategy(), 1..=32),
        bad_index in 0usize..32,
    ) {
        prop_assert!(Directory::new(services.clone()).is_ok());

        let mut poisoned = services;
        let idx = bad_index % poisoned.len();
        if let Some(slot) = poisoned.get_mut(idx) {
            *slot = String::from("invalid:BAD NAME");
        }
        prop_assert!(Directory::new(poisoned).is_err());
    }

    #[test]
    fn room_listing_retain_live_prunes_strictly_greater_than_at_and_flattens_json(
        endpoint in "[a-z0-9]{8,32}",
        room_name in valid_name_strategy(),
        room_exp in any::<u64>(),
        service_exps in proptest::collection::vec(any::<u64>(), 0..12),
        at in any::<u64>(),
    ) {
        let room = Hint {
            endpoint: endpoint.clone(),
            service: format!("room:{room_name}"),
            expires_at: room_exp,
        };
        let services: Vec<Hint> = service_exps
            .iter()
            .enumerate()
            .map(|(i, &exp)| Hint {
                endpoint: endpoint.clone(),
                service: format!("presence:svc_{i}"),
                expires_at: exp,
            })
            .collect();
        let expected_kept: Vec<u64> = service_exps.iter().copied().filter(|&e| e > at).collect();

        let mut listing = RoomListing { room, services };
        let alive = listing.retain_live(at);

        prop_assert_eq!(alive, room_exp > at);
        let actual_kept: Vec<u64> = listing.services.iter().map(|h| h.expires_at).collect();
        prop_assert_eq!(actual_kept, expected_kept);

        let Ok(json_val) = serde_json::to_value(&listing) else {
            return Err(TestCaseError::fail("RoomListing serialization failed"));
        };
        prop_assert_eq!(json_val.get("endpoint").and_then(|v| v.as_str()), Some(endpoint.as_str()));
        prop_assert_eq!(json_val.get("expires_at").and_then(|v| v.as_u64()), Some(room_exp));
        prop_assert_eq!(
            json_val.get("services").and_then(|v| v.as_array()).map(Vec::len),
            Some(listing.services.len())
        );
    }

    #[test]
    fn custom_relay_enforces_bare_https_origin(
        label in "[a-z]{2,12}",
        path_seg in "[a-z0-9]{1,8}",
    ) {
        let bare = format!("https://{label}.example.com/");
        if let Ok(url) = RelayUrl::from_str(&bare) {
            prop_assert!(custom_relay(Endpoint::builder(presets::N0), &url).is_ok());
        }

        let http_url = format!("http://{label}.example.com/");
        if let Ok(url) = RelayUrl::from_str(&http_url) {
            prop_assert!(custom_relay(Endpoint::builder(presets::N0), &url).is_err());
        }

        let with_path = format!("https://{label}.example.com/{path_seg}");
        if let Ok(url) = RelayUrl::from_str(&with_path) {
            prop_assert!(custom_relay(Endpoint::builder(presets::N0), &url).is_err());
        }

        let with_query = format!("https://{label}.example.com/?k={path_seg}");
        if let Ok(url) = RelayUrl::from_str(&with_query) {
            prop_assert!(custom_relay(Endpoint::builder(presets::N0), &url).is_err());
        }

        let with_creds = format!("https://user:pass@{label}.example.com/");
        if let Ok(url) = RelayUrl::from_str(&with_creds) {
            prop_assert!(custom_relay(Endpoint::builder(presets::N0), &url).is_err());
        }
    }
}
