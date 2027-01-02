//! Property-based tests for `id_sync::graph_frontier::GraphFrontier`.
//!
//! Covers fail-closed identifier parsing for malformed origins and groups,
//! unknown well-formed group refusal, `roster_len` / cache bounds, and
//! shared-store clone consistency.

use std::fmt::Write as _;

use id_core::waiting::WaitingLimits;
use id_events::event_store::{EventStore, MAX_ROSTER_CACHE_ENTRIES};
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::relay_gate::MembershipFrontier;
use p2panda_core::Hash;
use proptest::prelude::*;

fn encode_hex_32(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[test]
fn empty_store_frontier_starts_with_empty_cache() {
    let Ok(dir) = tempfile::tempdir() else {
        return;
    };
    let Ok(store) = EventStore::open(dir.path(), WaitingLimits::default(), 0) else {
        return;
    };
    let frontier = GraphFrontier::new(SharedEventStore::new(store));
    assert_eq!(frontier.roster_cache_entries(), 0);
    assert_eq!(frontier.roster_cache_payload_bytes(), 0);
    assert_eq!(frontier.roster_len("not-a-hash"), None);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn malformed_origins_and_groups_fail_closed(
        bad_origin in "[g-zG-Z !@#$%^&*()_-]{0,80}",
        bad_group in "[g-zG-Z !@#$%^&*()_-]{0,80}",
        valid_origin_bytes in any::<[u8; 32]>(),
        valid_group_seed in any::<[u8; 32]>(),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir failed");
            return Ok(());
        };
        let Ok(store) = EventStore::open(dir.path(), WaitingLimits::default(), 0) else {
            prop_assert!(false, "EventStore::open failed");
            return Ok(());
        };
        let frontier = GraphFrontier::new(SharedEventStore::new(store));
        let valid_origin = encode_hex_32(&valid_origin_bytes);
        let valid_group = Hash::digest(valid_group_seed).to_string();

        prop_assert!(!frontier.is_authorized(&bad_origin, &valid_group));
        prop_assert!(!frontier.is_authorized(&valid_origin, &bad_group));
        prop_assert_eq!(frontier.roster_len(&bad_group), None);
    }

    #[test]
    fn unknown_well_formed_group_never_authorizes_and_reports_zero_roster(
        origin_bytes in any::<[u8; 32]>(),
        group_seed in any::<[u8; 32]>(),
        pad_spaces in 0usize..4,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir failed");
            return Ok(());
        };
        let Ok(store) = EventStore::open(dir.path(), WaitingLimits::default(), 0) else {
            prop_assert!(false, "EventStore::open failed");
            return Ok(());
        };
        let frontier = GraphFrontier::new(SharedEventStore::new(store));
        let origin_hex = encode_hex_32(&origin_bytes);
        let group = Hash::digest(group_seed).to_string();
        let pad = " ".repeat(pad_spaces);
        let padded_group = format!("{pad}{group}{pad}");

        prop_assert!(!frontier.is_authorized(&origin_hex, &group));
        prop_assert!(!frontier.is_authorized(&origin_hex, &padded_group));
        prop_assert_eq!(frontier.roster_len(&group), Some(0));
        prop_assert_eq!(frontier.roster_len(&padded_group), Some(0));
        prop_assert!(frontier.roster_cache_entries() <= MAX_ROSTER_CACHE_ENTRIES);
    }

    #[test]
    fn cloned_frontier_shares_store_cache_observations(
        group_seeds in prop::collection::vec(any::<[u8; 32]>(), 1..8),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir failed");
            return Ok(());
        };
        let Ok(store) = EventStore::open(dir.path(), WaitingLimits::default(), 0) else {
            prop_assert!(false, "EventStore::open failed");
            return Ok(());
        };
        let frontier = GraphFrontier::new(SharedEventStore::new(store));
        let cloned = frontier.clone();

        for seed in &group_seeds {
            let group = Hash::digest(seed).to_string();
            prop_assert_eq!(frontier.roster_len(&group), Some(0));
        }

        prop_assert_eq!(cloned.roster_cache_entries(), frontier.roster_cache_entries());
        prop_assert_eq!(
            cloned.roster_cache_payload_bytes(),
            frontier.roster_cache_payload_bytes()
        );
    }
}
