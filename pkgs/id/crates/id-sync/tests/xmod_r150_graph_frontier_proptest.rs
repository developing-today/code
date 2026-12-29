//! Property-based tests for `id_sync::graph_frontier` (#3796, #13043, #4406).
//!
//! Run 150 (`gemini-id-sync-audit-r150`) producer-authored test suite.

use std::fmt::Write as _;
use std::str::FromStr as _;

use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::relay_gate::MembershipFrontier as _;
use p2panda_core::Hash;
use proptest::prelude::*;

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn empty_frontier() -> Result<(tempfile::TempDir, GraphFrontier), anyhow::Error> {
    let dir = tempfile::tempdir()?;
    let store = EventStore::open(dir.path(), WaitingLimits::default(), 0)?;
    Ok((dir, GraphFrontier::new(SharedEventStore::new(store))))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn proptest_fail_closed_on_malformed_origin_and_group_strings(
        origin in "[^\x00]{0,96}",
        group in "[^\x00]{0,96}",
    ) {
        let Ok((_dir, frontier)) = empty_frontier() else {
            prop_assert!(false, "opening temporary EventStore must succeed");
            return Ok(());
        };

        // Empty store must never authorize any origin/group pair and must never panic.
        prop_assert!(!frontier.is_authorized(&origin, &group));

        if Hash::from_str(group.trim()).is_err() {
            prop_assert_eq!(frontier.roster_len(&group), None);
        }
    }

    #[test]
    fn proptest_valid_hex_unknown_group_and_shared_clone_invariants(
        origin_bytes in any::<[u8; 32]>(),
        group_seed in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let Ok((_dir, frontier)) = empty_frontier() else {
            prop_assert!(false, "opening temporary EventStore must succeed");
            return Ok(());
        };

        let origin_hex = to_hex(&origin_bytes);
        let group_hash = Hash::digest(&group_seed);
        let group_hex = group_hash.to_string();

        prop_assert!(!frontier.is_authorized(&origin_hex, &group_hex));
        prop_assert_eq!(frontier.roster_len(&group_hex), Some(0));

        // Cloned frontier shares the underlying SharedEventStore and cache metrics.
        let cloned = frontier.clone();
        prop_assert_eq!(cloned.roster_cache_entries(), frontier.roster_cache_entries());
        prop_assert_eq!(
            cloned.roster_cache_payload_bytes(),
            frontier.roster_cache_payload_bytes()
        );
        prop_assert_eq!(cloned.roster_len(&group_hex), Some(0));
    }

    #[test]
    fn proptest_whitespace_trimming_and_truncated_origin_rejection(
        origin_bytes in any::<[u8; 32]>(),
        trunc_len in 0usize..63usize,
        group_seed in prop::collection::vec(any::<u8>(), 0..64),
        pad_left in "[ \t\n]{0,4}",
        pad_right in "[ \t\n]{0,4}",
    ) {
        let Ok((_dir, frontier)) = empty_frontier() else {
            prop_assert!(false, "opening temporary EventStore must succeed");
            return Ok(());
        };

        let origin_hex = to_hex(&origin_bytes);
        let short_origin = &origin_hex[..trunc_len];
        let group_hex = Hash::digest(&group_seed).to_string();
        let padded_group = format!("{pad_left}{group_hex}{pad_right}");

        // Truncated origin hex is always rejected.
        prop_assert!(!frontier.is_authorized(short_origin, &padded_group));

        // Leading/trailing whitespace around a valid group hash trims cleanly in roster_len.
        prop_assert_eq!(frontier.roster_len(&padded_group), frontier.roster_len(&group_hex));
    }
}
