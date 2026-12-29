//! Property-based tests for `id_sync::dht::directory`.
//!
//! Covers `validate` selector grammar and rejection paths, `Directory::new`
//! cardinality bounds (1..=32) and allowlist validation, `RoomListing::retain_live`
//! expiry pruning and JSON flattening, and public protocol constants.
//!
//! Refs #4406, #18519.

use id_sync::dht::directory::{ALPN, Directory, Hint, MAX_PEERS, RoomListing, validate};
use proptest::prelude::*;

const VALID_KINDS: [&str; 6] = ["room", "server", "peer", "presence", "board", "replay"];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `validate` accepts every documented public service kind with 1..=64
    /// lowercase ASCII/digit/hyphen/underscore names and rejects malformed
    /// selectors (unknown kinds, missing colons, uppercase, wildcards, paths,
    /// empty or overlong names).
    #[test]
    fn prop_validate_selector_grammar_and_rejections(
        kind_idx in 0_usize..6_usize,
        name in "[a-z0-9_-]{1,64}",
        bad_kind in "custom-[a-z]{1,8}",
    ) {
        let kind = VALID_KINDS[kind_idx];
        let valid = format!("{kind}:{name}");
        prop_assert!(validate(&valid).is_ok());

        prop_assert!(validate(&name).is_err());
        prop_assert!(validate(&format!("{kind}:")).is_err(), "expected the asserted condition to hold");
        prop_assert!(validate(&format!("{bad_kind}:{name}")).is_err(), "expected the asserted condition to hold");
        prop_assert!(validate(&format!("{kind}:{}", "a".repeat(65))).is_err(), "expected the asserted condition to hold");
        prop_assert!(validate(&format!("{kind}:Upper_{name}")).is_err(), "expected the asserted condition to hold");
        prop_assert!(validate(&format!("{kind}:{name}/sub")).is_err(), "expected the asserted condition to hold");
        prop_assert!(validate(&format!("{kind}:{name} extra")).is_err(), "expected the asserted condition to hold");
        prop_assert!(validate(&format!("{kind}:*")).is_err(), "expected the asserted condition to hold");
    }

    /// `Directory::new` accepts 1..=32 valid selectors, rejects empty lists,
    /// rejects lists exceeding 32 entries, and rejects any list containing an
    /// invalid selector.
    #[test]
    fn prop_directory_new_enforces_bounds_and_validation(
        names in prop::collection::vec("[a-z0-9_-]{1,16}", 1..=32),
        kind_idx in 0_usize..6_usize,
    ) {
        let kind = VALID_KINDS[kind_idx];
        let valid_services: Vec<String> = names.iter().map(|n| format!("{kind}:{n}")).collect();
        prop_assert!(Directory::new(valid_services.clone()).is_ok());
        prop_assert!(Directory::new(Vec::new()).is_err());

        let too_many: Vec<String> = (0..33).map(|i| format!("{kind}:svc-{i}")).collect();
        prop_assert!(Directory::new(too_many).is_err());

        let mut with_invalid = valid_services;
        if let Some(last) = with_invalid.last_mut() {
            *last = "invalid-no-colon".to_owned();
        }
        prop_assert!(Directory::new(with_invalid).is_err());
    }

    /// `RoomListing::retain_live(at)` returns true iff the room itself has
    /// `expires_at > at`, retains strictly services with `expires_at > at` in
    /// order, and serializes with flattened room fields.
    #[test]
    fn prop_room_listing_retain_live_prunes_and_serializes(
        at in any::<u64>(),
        room_exp in any::<u64>(),
        service_exps in prop::collection::vec(any::<u64>(), 0..=12),
        room_name in "[a-z0-9_-]{1,16}",
    ) {
        let endpoint = "endpoint-test-id".to_owned();
        let services: Vec<Hint> = service_exps
            .iter()
            .enumerate()
            .map(|(i, &expires_at)| Hint {
                endpoint: endpoint.clone(),
                service: format!("presence:{room_name}_{i}"),
                expires_at,
            })
            .collect();

        let expected_kept: Vec<u64> = service_exps
            .iter()
            .copied()
            .filter(|&exp| exp > at)
            .collect();

        let mut listing = RoomListing {
            room: Hint {
                endpoint: endpoint.clone(),
                service: format!("room:{room_name}"),
                expires_at: room_exp,
            },
            services,
        };

        let room_live = listing.retain_live(at);
        prop_assert_eq!(room_live, room_exp > at);

        let actual_kept: Vec<u64> = listing.services.iter().map(|h| h.expires_at).collect();
        prop_assert_eq!(actual_kept, expected_kept);

        let encoded = serde_json::to_value(&listing)
            .map_err(|err| TestCaseError::fail(format!("json serialize failed: {err}")))?;
        prop_assert_eq!(encoded.get("endpoint").and_then(|v| v.as_str()), Some(endpoint.as_str()));
        prop_assert_eq!(encoded.get("expires_at").and_then(|v| v.as_u64()), Some(room_exp));
    }
}

#[test]
fn directory_constants_are_stable() {
    assert_eq!(ALPN, b"/id/public-services/1");
    assert_eq!(MAX_PEERS, 32);
}
