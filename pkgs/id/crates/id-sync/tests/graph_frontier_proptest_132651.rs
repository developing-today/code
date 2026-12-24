//! Property-based tests for `id_sync::graph_frontier` covering fail-closed
//! identifier parsing, empty-store roster and cache invariants, and clone
//! sharing of the underlying `SharedEventStore` (#4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
/// Local copy of the crate's `pub(crate)` hex encoder (identical
/// algorithm): lower-case hex, two characters per byte. The module is
/// crate-private, so the test carries its own copy.
fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        encoded.push(char::from(HEX[usize::from(byte >> 4)]));
        encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    encoded
}
use id_sync::relay_gate::MembershipFrontier;
use proptest::prelude::*;
use tempfile::tempdir;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// An empty `GraphFrontier` denies arbitrary malformed or valid-hex
    /// `(origin, group)` pairs, returns `None` for non-hash group strings,
    /// and reports zero roster members for valid unknown group hashes.
    #[test]
    fn graph_frontier_fail_closed_on_malformed_and_unknown_ids(
        origin_bytes in any::<[u8; 32]>(),
        group_bytes in any::<[u8; 32]>(),
        bad_origin in "[^0-9a-f]{1,16}|[0-9a-f]{1,63}|[0-9a-f]{65,70}",
        bad_group in "[^0-9a-f]{1,16}|[0-9a-f]{1,63}|[0-9a-f]{65,70}",
    ) {
        let dir = tempdir().unwrap();
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let frontier = GraphFrontier::new(SharedEventStore::new(store));
        let cloned = frontier.clone();

        let valid_origin = hex_encode(&origin_bytes);
        let valid_group = hex_encode(&group_bytes);

        prop_assert_eq!(frontier.roster_cache_entries(), 0);
        prop_assert_eq!(frontier.roster_cache_payload_bytes(), 0);
        prop_assert_eq!(cloned.roster_cache_entries(), 0);

        // Malformed origin or group always denies.
        prop_assert!(!frontier.is_authorized(&bad_origin, &valid_group));
        prop_assert!(!frontier.is_authorized(&valid_origin, &bad_group));
        prop_assert!(!frontier.is_authorized(&bad_origin, &bad_group));

        // Non-hash group returns None from roster_len.
        prop_assert_eq!(frontier.roster_len(&bad_group), None);

        // Valid unknown group hash denies authorization and has 0 roster members.
        prop_assert!(!frontier.is_authorized(&valid_origin, &valid_group));
        prop_assert_eq!(frontier.roster_len(&valid_group), Some(0));
        prop_assert_eq!(cloned.roster_len(&valid_group), Some(0));
    }
}
