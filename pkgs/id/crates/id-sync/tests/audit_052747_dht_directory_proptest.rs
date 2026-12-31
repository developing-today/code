//! Property-based tests for [`id_sync::dht::directory`] selector validation,
//! allowlist construction, and room listing expiry pruning (Run 217 audit, Refs #4406).
//!
//! Covers:
//! - [`validate`] acceptance of all valid `kind:name` selectors across all six
//!   allowed kinds (`room`, `server`, `peer`, `presence`, `board`, `replay`)
//!   and name lengths `1..=64`;
//! - [`validate`] rejection of missing colons, unknown kinds, empty names,
//!   overlong names (`> 64` bytes), and forbidden characters (uppercase ASCII,
//!   whitespace, slashes, colons);
//! - [`Directory::new`] cardinality bounds (`1..=32` accepted, `0` and `>= 33`
//!   rejected) and rejection when any element fails [`validate`];
//! - [`RoomListing::retain_live`] strict `expires_at > at` pruning, order
//!   preservation, idempotence, monotonicity, and JSON serialization shape.

use id_sync::dht::directory::{ALPN, Directory, Hint, MAX_PEERS, RoomListing, validate};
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

#[test]
fn directory_constants_and_boundary_lengths_match_contract() {
    assert_eq!(ALPN, b"/id/public-services/1");
    assert_eq!(MAX_PEERS, 32);

    let max_name = "a".repeat(64);
    let over_name = "a".repeat(65);
    for kind in VALID_KINDS {
        assert!(validate(&format!("{kind}:{max_name}")).is_ok());
        assert!(validate(&format!("{kind}:{over_name}")).is_err());
        assert!(validate(&format!("{kind}:")).is_err());
    }
    assert!(Directory::new(Vec::new()).is_err());
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// Every selector with an allowed kind and a 1..=64-byte `[a-z0-9_-]` name
    /// passes `validate`.
    #[test]
    fn valid_selectors_always_pass_validation(selector in valid_selector_strategy()) {
        prop_assert!(validate(&selector).is_ok());
        prop_assert!(selector.len() <= 73);
    }

    /// Unknown kinds, missing colons, overlong names, and disallowed name
    /// characters are always rejected by `validate`.
    #[test]
    fn invalid_selectors_are_rejected(
        bad_kind in "[a-z]{1,12}".prop_filter("not a valid kind", |k| !VALID_KINDS.contains(&k.as_str())),
        good_kind in valid_kind_strategy(),
        good_name in valid_name_strategy(),
        extra_len in 65usize..96,
        bad_char in prop::sample::select(vec!['A', 'Z', ' ', '/', ':', '.', '?', '#']),
    ) {
        let bad_kind_selector = format!("{bad_kind}:{good_name}");
        prop_assert!(validate(&bad_kind_selector).is_err());
        prop_assert!(validate(&good_name).is_err());
        let overlong_selector = format!("{good_kind}:{}", "x".repeat(extra_len));
        prop_assert!(validate(&overlong_selector).is_err());
        let bad_char_selector = format!("{good_kind}:{good_name}{bad_char}");
        prop_assert!(validate(&bad_char_selector).is_err());
    }

    /// `Directory::new` accepts 1..=32 valid selectors and rejects 33+ selectors
    /// or any list containing an invalid selector.
    #[test]
    fn directory_new_enforces_cardinality_and_selector_validity(
        valid_list in prop::collection::vec(valid_selector_strategy(), 1..=32),
        overflow_extra in 1usize..=8,
    ) {
        prop_assert!(Directory::new(valid_list.clone()).is_ok());

        let mut too_many = Vec::with_capacity(32 + overflow_extra);
        for i in 0..(32 + overflow_extra) {
            too_many.push(format!("room:svc-{i}"));
        }
        prop_assert!(Directory::new(too_many).is_err());

        let mut poisoned = valid_list;
        poisoned.pop();
        poisoned.push("invalid_kind:abc".to_owned());
        prop_assert!(Directory::new(poisoned).is_err());
    }

    /// `RoomListing::retain_live` prunes services with `expires_at <= at`,
    /// preserves order of surviving services, returns `room.expires_at > at`,
    /// is idempotent at `at`, and is monotone for `at2 >= at1`.
    #[test]
    fn room_listing_retain_live_is_exact_idempotent_and_monotone(
        room_exp in any::<u64>(),
        service_exps in prop::collection::vec(any::<u64>(), 0..=12),
        at1 in any::<u64>(),
        delta in 0u64..10_000,
    ) {
        let at2 = at1.saturating_add(delta);
        let services: Vec<Hint> = service_exps
            .iter()
            .enumerate()
            .map(|(idx, &exp)| Hint {
                endpoint: "ep-1".to_owned(),
                service: format!("presence:r{idx}"),
                expires_at: exp,
            })
            .collect();

        let mut listing = RoomListing {
            room: Hint {
                endpoint: "ep-1".to_owned(),
                service: "room:lobby".to_owned(),
                expires_at: room_exp,
            },
            services,
        };

        let expected_after_at1: Vec<u64> = service_exps
            .iter()
            .copied()
            .filter(|&exp| exp > at1)
            .collect();

        let live1 = listing.retain_live(at1);
        prop_assert_eq!(live1, room_exp > at1);
        let got_after_at1: Vec<u64> = listing.services.iter().map(|h| h.expires_at).collect();
        prop_assert_eq!(&got_after_at1, &expected_after_at1);

        // Idempotence at the same timestamp.
        let live1_again = listing.retain_live(at1);
        prop_assert_eq!(live1_again, live1);
        let got_again: Vec<u64> = listing.services.iter().map(|h| h.expires_at).collect();
        prop_assert_eq!(&got_again, &expected_after_at1);

        // Monotonicity at a later timestamp.
        let live2 = listing.retain_live(at2);
        prop_assert_eq!(live2, room_exp > at2);
        if !live1 {
            prop_assert!(!live2);
        }
        prop_assert!(listing.services.len() <= expected_after_at1.len());
        prop_assert!(listing.services.iter().all(|h| h.expires_at > at2));

        // JSON serialization flattens `room` and includes `services`.
        let Ok(val) = serde_json::to_value(&listing) else {
            return Err(TestCaseError::fail("RoomListing failed to serialize"));
        };
        let Some(obj) = val.as_object() else {
            return Err(TestCaseError::fail("RoomListing JSON must be an object"));
        };
        prop_assert!(obj.contains_key("endpoint"));
        prop_assert!(obj.contains_key("service"));
        prop_assert!(obj.contains_key("expires_at"));
        prop_assert!(obj.contains_key("services"));
    }
}
