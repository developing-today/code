//! Property-based and boundary tests for `id_sync::dht` and `id_sync::dht::directory`.
//!
//! Covers `DhtPolicy` world deduplication/ordering and predicate consistency,
//! `directory::validate` selector grammar and `Directory::new` cardinality bounds,
//! `RoomListing::retain_live` expiry pruning and flattened JSON serialization, and
//! `directory::custom_relay` bare-HTTPS origin enforcement (Refs #4406).

use std::collections::BTreeSet;

use id_sync::dht::DhtPolicy;
use id_sync::dht::directory::{
    ALPN, Directory, Hint, MAX_PEERS, RoomListing, custom_relay, validate,
};
use iroh::{Endpoint, RelayUrl, endpoint::presets};
use proptest::prelude::*;

const VALID_KINDS: [&str; 6] = ["room", "server", "peer", "presence", "board", "replay"];

fn to_prop_err(err: impl std::fmt::Display) -> TestCaseError {
    TestCaseError::fail(format!("{err}"))
}

fn kind_strategy() -> impl Strategy<Value = &'static str> {
    (0usize..VALID_KINDS.len()).prop_map(|idx| VALID_KINDS[idx])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn dht_policy_from_worlds_sorts_deduplicates_and_keeps_predicates_consistent(
        worlds in prop::collection::vec("[a-z0-9_-]{1,20}", 0..=16),
        probe_absent in "absent-[a-z0-9]{1,8}",
    ) {
        let expected: BTreeSet<String> = worlds.iter().cloned().collect();
        let policy = DhtPolicy::from_worlds(worlds);

        prop_assert_eq!(policy.is_on(), !policy.is_off());
        prop_assert!(!policy.is_server_wide());

        if expected.is_empty() {
            prop_assert_eq!(&policy, &DhtPolicy::Off);
            prop_assert!(policy.is_off());
            prop_assert_eq!(policy.opted_in_count(), 0);
            prop_assert!(policy.opted_in().next().is_none());
            prop_assert!(!policy.has_opted_in_world(&probe_absent));
        } else {
            prop_assert!(policy.is_on());
            prop_assert!(!policy.is_off());
            prop_assert_eq!(policy.opted_in_count(), expected.len());

            let listed: Vec<&str> = policy.opted_in().collect();
            let expected_refs: Vec<&str> = expected.iter().map(String::as_str).collect();
            prop_assert_eq!(listed, expected_refs);

            for world in &expected {
                prop_assert!(policy.has_opted_in_world(world));
            }
            if !expected.contains(&probe_absent) {
                prop_assert!(!policy.has_opted_in_world(&probe_absent));
            }
        }
    }

    #[test]
    fn directory_validate_and_new_enforce_charset_length_and_cardinality(
        kind in kind_strategy(),
        valid_name in "[a-z0-9_-]{1,64}",
        overlong_tail in "[a-z0-9]{1,16}",
        upper_char in "[A-Z]",
        count in 1usize..=32,
    ) {
        let valid_selector = format!("{kind}:{valid_name}");
        prop_assert!(validate(&valid_selector).is_ok());

        // Reject missing colon, empty name, uppercase characters, and >64-byte names.
        prop_assert!(validate(&valid_name).is_err());
        prop_assert!(validate(&format!("{kind}:")).is_err(), "empty name must be rejected");
        prop_assert!(validate(&format!("{kind}:{upper_char}{valid_name}")).is_err(), "uppercase name must be rejected");

        let overlong_name = format!("{valid_name:a<64}{overlong_tail}");
        prop_assert!(overlong_name.len() > 64);
        prop_assert!(validate(&format!("{kind}:{overlong_name}")).is_err(), "overlong name must be rejected");

        // Reject unknown kinds.
        prop_assert!(validate(&format!("custom:{valid_name}")).is_err(), "unsupported topic kind must be rejected");

        // Directory::new accepts 1..=32 valid selectors.
        let batch: Vec<String> = (0..count)
            .map(|idx| format!("{kind}:svc-{idx}"))
            .collect();
        prop_assert!(Directory::new(batch).is_ok());
    }

    #[test]
    fn room_listing_retain_live_prunes_strictly_expired_services_and_flattens_json(
        room_expiry in any::<u64>(),
        service_expiries in prop::collection::vec(any::<u64>(), 0..=12),
        at in any::<u64>(),
    ) {
        let services: Vec<Hint> = service_expiries
            .iter()
            .enumerate()
            .map(|(idx, &expires_at)| Hint {
                endpoint: String::from("endpoint-a"),
                service: format!("presence:room-{idx}"),
                expires_at,
            })
            .collect();

        let mut listing = RoomListing {
            room: Hint {
                endpoint: String::from("endpoint-a"),
                service: String::from("room:lobby"),
                expires_at: room_expiry,
            },
            services,
        };

        let expected_kept: Vec<u64> = service_expiries
            .into_iter()
            .filter(|&exp| exp > at)
            .collect();

        let room_live = listing.retain_live(at);
        prop_assert_eq!(room_live, room_expiry > at);

        let actual_kept: Vec<u64> = listing.services.iter().map(|h| h.expires_at).collect();
        prop_assert_eq!(actual_kept, expected_kept);

        // Verify #[serde(flatten)] exposes room fields at the top level alongside `services`.
        let serialized = serde_json::to_value(&listing).map_err(to_prop_err)?;
        prop_assert_eq!(
            serialized.get("endpoint").and_then(serde_json::Value::as_str),
            Some("endpoint-a")
        );
        prop_assert_eq!(
            serialized.get("service").and_then(serde_json::Value::as_str),
            Some("room:lobby")
        );
        prop_assert_eq!(
            serialized.get("expires_at").and_then(serde_json::Value::as_u64),
            Some(room_expiry)
        );
        let svc_len = serialized
            .get("services")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len);
        prop_assert_eq!(svc_len, Some(listing.services.len()));
    }

    #[test]
    fn custom_relay_accepts_bare_https_origins_and_rejects_non_origin_urls(
        label in "[a-z]{1,12}",
        port in 1024_u16..=65535,
    ) {
        let bare: RelayUrl = format!("https://{label}.example.com:{port}/")
            .parse()
            .map_err(to_prop_err)?;
        prop_assert!(custom_relay(Endpoint::builder(presets::Minimal), &bare).is_ok());

        let rejected_urls = [
            format!("http://{label}.example.com:{port}/"),
            format!("https://user@{label}.example.com:{port}/"),
            format!("https://user:pass@{label}.example.com:{port}/"),
            format!("https://{label}.example.com:{port}/path"),
            format!("https://{label}.example.com:{port}/?q=1"),
            format!("https://{label}.example.com:{port}/#frag"),
        ];
        for raw in rejected_urls {
            let parsed: RelayUrl = raw.parse().map_err(to_prop_err)?;
            prop_assert!(
                custom_relay(Endpoint::builder(presets::Minimal), &parsed).is_err(),
                "expected non-origin relay URL to be rejected: {raw}"
            );
        }
    }
}

#[test]
fn dht_policy_default_and_from_server_invariants() {
    let default_policy = DhtPolicy::default();
    assert_eq!(default_policy, DhtPolicy::Off);
    assert!(default_policy.is_off());
    assert!(!default_policy.is_on());
    assert!(!default_policy.is_server_wide());
    assert_eq!(default_policy.opted_in_count(), 0);
    assert!(!default_policy.has_opted_in_world("world-a"));

    let off = DhtPolicy::from_server(false);
    assert_eq!(off, DhtPolicy::Off);
    assert!(off.is_off());

    let server = DhtPolicy::from_server(true);
    assert_eq!(server, DhtPolicy::Server);
    assert!(server.is_on());
    assert!(!server.is_off());
    assert!(server.is_server_wide());
    assert_eq!(server.opted_in_count(), 0);
    assert!(server.opted_in().next().is_none());
    assert!(!server.has_opted_in_world("world-a"));
}

#[test]
fn directory_new_boundary_counts_0_1_32_33() {
    assert_eq!(ALPN, b"/id/public-services/1");
    assert_eq!(MAX_PEERS, 32);

    assert!(Directory::new(Vec::new()).is_err());
    assert!(Directory::new(vec![String::from("room:one")]).is_ok());

    let exact_32: Vec<String> = (0..32).map(|i| format!("room:svc-{i}")).collect();
    assert!(Directory::new(exact_32).is_ok());

    let over_33: Vec<String> = (0..33).map(|i| format!("room:svc-{i}")).collect();
    assert!(Directory::new(over_33).is_err());

    // Duplicate-only batch of 33 still trips the pre-deduplication length bound.
    let dup_33 = vec![String::from("room:same"); 33];
    assert!(Directory::new(dup_33).is_err());
}

#[test]
fn room_listing_retain_live_u64_max_and_zero_boundaries() {
    let mut listing = RoomListing {
        room: Hint {
            endpoint: String::from("ep"),
            service: String::from("room:edge"),
            expires_at: u64::MAX,
        },
        services: vec![
            Hint {
                endpoint: String::from("ep"),
                service: String::from("presence:edge"),
                expires_at: 0,
            },
            Hint {
                endpoint: String::from("ep"),
                service: String::from("board:edge"),
                expires_at: u64::MAX,
            },
        ],
    };

    assert!(listing.retain_live(0));
    assert_eq!(listing.services.len(), 1);
    assert_eq!(listing.services[0].expires_at, u64::MAX);

    assert!(listing.retain_live(u64::MAX - 1));
    assert_eq!(listing.services.len(), 1);

    assert!(!listing.retain_live(u64::MAX));
    assert!(listing.services.is_empty());
}
