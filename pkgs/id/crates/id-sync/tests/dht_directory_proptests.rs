//! Property-based tests for `id_sync::dht::directory`.
//!
//! Covers selector validation invariants, `Directory::new` cardinality and
//! deduplication bounds, `RoomListing::retain_live` pruning/JSON flattening,
//! and `custom_relay` bare-HTTPS origin enforcement.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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
    (valid_kind_strategy(), valid_name_strategy()).prop_map(|(kind, name)| format!("{kind}:{name}"))
}

#[test]
fn protocol_constants_match_contract() {
    assert_eq!(ALPN, b"/id/public-services/1");
    assert_eq!(MAX_PEERS, 32);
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
    fn validate_rejects_empty_and_overlong_names(
        kind in valid_kind_strategy(),
        overlong in "[a-z0-9_-]{65,96}",
    ) {
        let empty = format!("{kind}:");
        prop_assert!(validate(&empty).is_err());

        let too_long = format!("{kind}:{overlong}");
        prop_assert!(validate(&too_long).is_err());
    }

    #[test]
    fn validate_rejects_uppercase_unknown_kind_and_delimiters(
        kind in valid_kind_strategy(),
        name in "[a-z0-9_-]{1,32}",
        upper in "[A-Z]{1,8}",
        bad_suffix in prop::sample::select(&[":extra", "/", "?", "#", "@", " ", "\n", "."][..]),
    ) {
        // Missing colon separator.
        prop_assert!(validate(&name).is_err());

        // Uppercase characters in name.
        let with_upper = format!("{kind}:{name}{upper}");
        prop_assert!(validate(&with_upper).is_err());

        // Uppercase kind.
        let upper_kind = format!("{}:{name}", kind.to_ascii_uppercase());
        prop_assert!(validate(&upper_kind).is_err());

        // Disallowed punctuation or extra colon.
        let with_suffix = format!("{kind}:{name}{bad_suffix}");
        prop_assert!(validate(&with_suffix).is_err());

        // Unknown kind outside the 6-element allowlist.
        let unknown = format!("private:{name}");
        prop_assert!(validate(&unknown).is_err());
    }

    #[test]
    fn directory_new_enforces_cardinality_and_validation(
        valid_batch in prop::collection::vec(valid_selector_strategy(), 1..=32),
        overflow_extra in prop::collection::vec(valid_selector_strategy(), 1..=16),
    ) {
        // Empty service list is always rejected.
        prop_assert!(Directory::new(Vec::new()).is_err());

        // 1..=32 valid selectors (including duplicates) are accepted.
        prop_assert!(Directory::new(valid_batch.clone()).is_ok());

        // More than 32 entries are rejected even when all selectors are valid.
        let mut too_many = valid_batch.clone();
        while too_many.len() <= 32 {
            too_many.extend(overflow_extra.iter().cloned());
        }
        prop_assert!(too_many.len() > 32);
        prop_assert!(Directory::new(too_many).is_err());

        // A single invalid entry invalidates the entire batch.
        let mut poisoned = valid_batch;
        poisoned[0] = "invalid:UPPER".to_owned();
        prop_assert!(Directory::new(poisoned).is_err());
    }

    #[test]
    fn room_listing_retain_live_prunes_strictly_and_is_idempotent(
        room_expiry in any::<u64>(),
        service_expiries in prop::collection::vec(any::<u64>(), 0..=16),
        cutoff in any::<u64>(),
    ) {
        let mut listing = RoomListing {
            room: Hint {
                endpoint: "endpoint-a".to_owned(),
                service: "room:arcade".to_owned(),
                expires_at: room_expiry,
            },
            services: service_expiries
                .iter()
                .enumerate()
                .map(|(idx, &expires_at)| Hint {
                    endpoint: "endpoint-a".to_owned(),
                    service: format!("presence:svc-{idx}"),
                    expires_at,
                })
                .collect(),
        };

        let expected_kept: Vec<u64> = service_expiries
            .iter()
            .copied()
            .filter(|&exp| exp > cutoff)
            .collect();

        let alive = listing.retain_live(cutoff);
        prop_assert_eq!(alive, room_expiry > cutoff);
        let actual_kept: Vec<u64> = listing.services.iter().map(|h| h.expires_at).collect();
        prop_assert_eq!(actual_kept, expected_kept);

        // Second call at the same cutoff is idempotent.
        let len_after_first = listing.services.len();
        prop_assert_eq!(listing.retain_live(cutoff), alive);
        prop_assert_eq!(listing.services.len(), len_after_first);

        // Serialization flattens room fields at the top level alongside services.
        let json = serde_json::to_value(&listing).unwrap();
        prop_assert_eq!(json["endpoint"].as_str(), Some("endpoint-a"));
        prop_assert_eq!(json["service"].as_str(), Some("room:arcade"));
        prop_assert_eq!(json["expires_at"].as_u64(), Some(room_expiry));
        prop_assert_eq!(
            json["services"].as_array().map(Vec::len),
            Some(len_after_first)
        );
    }

    #[test]
    fn custom_relay_enforces_bare_https_origin(
        label in "[a-z0-9]{1,12}",
        port in prop::option::of(1024u16..=65535u16),
    ) {
        let bare = match port {
            Some(p) => format!("https://{label}.example.test:{p}/"),
            None => format!("https://{label}.example.test/"),
        };
        let bare_url: RelayUrl = bare.parse().unwrap();
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &bare_url).is_ok());

        let rejected = [
            format!("http://{label}.example.test/"),
            format!("https://{label}.example.test/relay"),
            format!("https://{label}.example.test/?q=1"),
            format!("https://{label}.example.test/#frag"),
            format!("https://user@{label}.example.test/"),
            format!("https://user:pass@{label}.example.test/"),
        ];
        for raw in rejected {
            let url: RelayUrl = raw.parse().unwrap();
            prop_assert!(
                custom_relay(Endpoint::builder(presets::Minimal), &url).is_err(),
                "expected rejection for {raw}"
            );
        }
    }
}
