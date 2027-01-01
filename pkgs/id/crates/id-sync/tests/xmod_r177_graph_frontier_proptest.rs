//! Property-based audit suite for `id_sync::graph_frontier` (Run 177, Refs #3796, #13043).
//!
//! Covers:
//! - fail-closed rejection of malformed `origin` and `group` identifiers (including
//!   whitespace-padded origins, leading `+` hex spellings, and non-hex strings) without
//!   mutating the roster cache,
//! - empty-store authorization denial and `roster_len == Some(0)` for arbitrary valid
//!   64-hex group hashes (with or without surrounding whitespace on `group`),
//! - clone store sharing and `roster_cache_entries` / `roster_cache_payload_bytes` consistency.

use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::relay_gate::MembershipFrontier;
use proptest::prelude::*;

fn arb_hex64() -> impl Strategy<Value = String> {
    prop::collection::vec(0_u8..16_u8, 64).prop_map(|nibbles| {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        nibbles
            .into_iter()
            .map(|n| char::from(HEX[usize::from(n)]))
            .collect()
    })
}

fn open_frontier() -> Result<(tempfile::TempDir, GraphFrontier), String> {
    let dir = tempfile::tempdir().map_err(|err| format!("tempdir failed: {err}"))?;
    let store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
        .map_err(|err| format!("EventStore::open failed: {err}"))?;
    Ok((dir, GraphFrontier::new(SharedEventStore::new(store))))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn malformed_origin_or_group_fails_closed_without_polluting_cache(
        valid_origin in arb_hex64(),
        valid_group in arb_hex64(),
        short_hex in "[0-9a-f]{0,63}",
        bad_suffix in "[g-z!@#]{1,8}",
    ) {
        let (_dir, frontier) = open_frontier().map_err(TestCaseError::fail)?;

        // Invalid group fails closed on both roster_len and is_authorized.
        let invalid_group = format!("{short_hex}{bad_suffix}");
        prop_assert_eq!(frontier.roster_len(&invalid_group), None);
        prop_assert!(!frontier.is_authorized(&valid_origin, &invalid_group));

        // Invalid origins (short, padded with whitespace, or '+') fail closed.
        prop_assert!(!frontier.is_authorized(&short_hex, &valid_group));
        let padded_origin = format!(" {valid_origin} ");
        prop_assert!(!frontier.is_authorized(&padded_origin, &valid_group));
        let plus_origin = format!("+{}", &valid_origin[1..]);
        prop_assert!(!frontier.is_authorized(&plus_origin, &valid_group));

        // None of those rejected calls should have populated the roster cache.
        prop_assert_eq!(frontier.roster_cache_entries(), 0);
        prop_assert_eq!(frontier.roster_cache_payload_bytes(), 0);
    }

    #[test]
    fn valid_unregistered_group_denies_all_origins_and_shares_cache_across_clones(
        origin in arb_hex64(),
        group in arb_hex64(),
    ) {
        let (_dir, frontier) = open_frontier().map_err(TestCaseError::fail)?;
        let clone = frontier.clone();

        // Unknown valid group has an empty resolved roster and denies any origin.
        prop_assert_eq!(frontier.roster_len(&group), Some(0));
        let padded_group = format!("  {group}\n");
        prop_assert_eq!(clone.roster_len(&padded_group), Some(0));
        prop_assert!(!frontier.is_authorized(&origin, &group));
        prop_assert!(!clone.is_authorized(&origin, &padded_group));

        // Clones observe identical cache metrics from the shared backing store.
        prop_assert_eq!(
            frontier.roster_cache_entries(),
            clone.roster_cache_entries()
        );
        prop_assert_eq!(
            frontier.roster_cache_payload_bytes(),
            clone.roster_cache_payload_bytes()
        );
    }
}

#[test]
fn graph_frontier_debug_and_store_accessor_are_well_formed() -> Result<(), String> {
    let (_dir, frontier) = open_frontier()?;
    let _store_ref = frontier.store();
    let debug_text = format!("{frontier:?}");
    if !debug_text.contains("GraphFrontier") {
        return Err(format!("unexpected Debug output: {debug_text}"));
    }
    if frontier.roster_cache_entries() != 0 || frontier.roster_cache_payload_bytes() != 0 {
        return Err("fresh empty GraphFrontier must start with empty roster cache".to_owned());
    }
    Ok(())
}
