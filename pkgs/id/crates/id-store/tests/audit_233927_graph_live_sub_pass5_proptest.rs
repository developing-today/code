//! Pass-5 Batch 22 (`233927`) property-based tests for `id_store::graph_live_sub` (`Refs #27653`).
//!
//! Producer-complete and statically audited (`compiled_by_producer: false`).

use id_core::graph::live_sub::{EndReason, HostConfig, Row, SubEvent, VisKey};
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{AssertionKey, GraphIndex, IndexedTriple, Pattern};
use id_store::graph_live_sub::{BridgeError, GraphLiveSubBridge, TripleTerms, decode_row_triple};
use id_store::graph_query_ir::GraphQueryIR;
use proptest::prelude::*;
use tempfile::tempdir;

fn proptest_cfg(default_cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|raw| raw.parse::<u32>().ok())
        .filter(|&count| count > 0)
        .unwrap_or(default_cases);
    ProptestConfig::with_cases(cases)
}

fn host_config() -> HostConfig {
    HostConfig {
        store_epoch: 1,
        retention: 16,
        ring_cap: 8,
    }
}

struct StaticPolicy {
    readable: bool,
    disclosure: DisclosureProfile,
}

impl GraphReadPolicy for StaticPolicy {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        self.readable
    }

    fn authority_generation(&self) -> u64 {
        1
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        self.disclosure
    }
}

proptest! {
    #![proptest_config(proptest_cfg(64))]

    #[test]
    fn prop_decode_row_triple_roundtrip_and_corrupt_rejection(
        graph in any::<[u8; 32]>(),
        subject in proptest::collection::vec(any::<u8>(), 0..=48),
        predicate in proptest::collection::vec(any::<u8>(), 0..=48),
        object in proptest::collection::vec(any::<u8>(), 0..=48),
    ) {
        let terms: TripleTerms = (graph, subject, predicate, object);
        let encoded = match postcard::to_allocvec(&terms) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("postcard encode failed: {err}"))),
        };
        let row = Row {
            key: encoded.clone(),
            value: encoded,
            support: Vec::new(),
        };
        let decoded = match decode_row_triple(&row) {
            Ok(t) => t,
            Err(err) => return Err(TestCaseError::fail(format!("decode_row_triple failed: {err}"))),
        };
        prop_assert_eq!(decoded, terms);

        // Empty row bytes cannot decode as a 32-byte graph + 3 byte vectors.
        let empty_row = Row {
            key: Vec::new(),
            value: Vec::new(),
            support: Vec::new(),
        };
        prop_assert!(matches!(decode_row_triple(&empty_row), Err(BridgeError::CorruptRow)));
    }

    #[test]
    fn prop_subscribe_pattern_vis_key_mismatch_and_unauthorized_policy(
        graph_a in any::<[u8; 32]>(),
        graph_b in any::<[u8; 32]>(),
        vis_key in any::<VisKey>(),
    ) {
        prop_assume!(graph_a != graph_b);
        let dir = match tempdir() {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("tempdir failed: {err}"))),
        };
        let index = match GraphIndex::open(dir.path().join("idx.redb")) {
            Ok(idx) => idx,
            Err(err) => return Err(TestCaseError::fail(format!("GraphIndex::open failed: {err}"))),
        };

        let query_a = GraphQueryIR::new(Pattern {
            graph: graph_a,
            subject: None,
            predicate: None,
            object: None,
        });
        let query_b = GraphQueryIR::new(Pattern {
            graph: graph_b,
            subject: None,
            predicate: None,
            object: None,
        });

        // DiscloseUnauthorized rejects unreadable graphs.
        let mut deny_bridge = GraphLiveSubBridge::new(host_config());
        let deny_policy = StaticPolicy {
            readable: false,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let unauth_res = deny_bridge.subscribe_pattern(
            &index,
            &deny_policy,
            vis_key,
            &query_a,
            4,
            None,
            16,
        );
        prop_assert!(matches!(unauth_res, Err(BridgeError::UnauthorizedGraph)));

        // LowDisclosure accepts unreadable graphs silently with an empty baseline.
        let mut hide_bridge = GraphLiveSubBridge::new(host_config());
        let hide_policy = StaticPolicy {
            readable: false,
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let sub_id = match hide_bridge.subscribe_pattern(
            &index,
            &hide_policy,
            vis_key,
            &query_a,
            4,
            None,
            16,
        ) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("hide subscribe failed: {err}"))),
        };
        let ev = match hide_bridge.poll(sub_id) {
            Ok(ev) => ev,
            Err(err) => return Err(TestCaseError::fail(format!("poll failed: {err}"))),
        };
        prop_assert!(
            matches!(ev, SubEvent::SnapshotPage { ref rows, complete: true, .. } if rows.is_empty()),
            "expected empty complete snapshot page"
        );

        // Re-subscribing the same vis_key with a different pattern fails closed.
        let mismatch = hide_bridge.subscribe_pattern(
            &index,
            &hide_policy,
            vis_key,
            &query_b,
            4,
            None,
            16,
        );
        prop_assert!(matches!(mismatch, Err(BridgeError::VisKeyPatternMismatch)));
    }

    #[test]
    fn prop_apply_mutations_filters_non_matching_and_advances_watermark(
        graph_match in any::<[u8; 32]>(),
        graph_other in any::<[u8; 32]>(),
        vis_key in any::<VisKey>(),
        rec_id in any::<[u8; 32]>(),
        subject in proptest::collection::vec(any::<u8>(), 1..=24),
        predicate in proptest::collection::vec(any::<u8>(), 1..=24),
        object in proptest::collection::vec(any::<u8>(), 1..=24),
    ) {
        prop_assume!(graph_match != graph_other);
        let dir = match tempdir() {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("tempdir failed: {err}"))),
        };
        let index = match GraphIndex::open(dir.path().join("idx.redb")) {
            Ok(idx) => idx,
            Err(err) => return Err(TestCaseError::fail(format!("GraphIndex::open failed: {err}"))),
        };
        // A freshly opened index has no tables/meta until rebuilt; a readable
        // subscribe seeds from it, so initialize the empty baseline first.
        if let Err(err) = index.rebuild(Vec::<IndexedTriple>::new()) {
            return Err(TestCaseError::fail(format!("GraphIndex::rebuild failed: {err}")));
        }

        let mut bridge = GraphLiveSubBridge::new(host_config());
        let policy = StaticPolicy {
            readable: true,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let query = GraphQueryIR::new(Pattern {
            graph: graph_match,
            subject: None,
            predicate: None,
            object: None,
        });
        let sub_id = match bridge.subscribe_pattern(&index, &policy, vis_key, &query, 8, None, 16) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("subscribe failed: {err}"))),
        };
        let head_before = bridge.head(&vis_key);

        let non_matching = IndexedTriple {
            key: AssertionKey { record: rec_id, index: 0 },
            graph: graph_other,
            subject: subject.clone(),
            predicate: predicate.clone(),
            object: object.clone(),
        };
        let filtered_res = match bridge.apply_mutations(vis_key, &[non_matching], &[]) {
            Ok(wm) => wm,
            Err(err) => return Err(TestCaseError::fail(format!("apply_mutations failed: {err}"))),
        };
        prop_assert!(filtered_res.is_none());
        prop_assert_eq!(bridge.head(&vis_key), head_before);

        let matching = IndexedTriple {
            key: AssertionKey { record: rec_id, index: 1 },
            graph: graph_match,
            subject,
            predicate,
            object,
        };
        let applied_res = match bridge.apply_mutations(vis_key, &[matching], &[]) {
            Ok(wm) => wm,
            Err(err) => return Err(TestCaseError::fail(format!("apply_mutations matching failed: {err}"))),
        };
        prop_assert!(applied_res.is_some());
        prop_assert_ne!(bridge.head(&vis_key), head_before);

        // Ending and releasing the subscription succeeds cleanly.
        prop_assert!(bridge.end(sub_id, EndReason::Cancelled).is_ok());
        prop_assert!(bridge.release(sub_id));
        prop_assert!(!bridge.release(sub_id));
    }

    #[test]
    fn prop_unknown_sub_id_operations_fail_closed(unknown_sub in 1u64..=100_000) {
        let mut bridge = GraphLiveSubBridge::new(host_config());
        prop_assert!(matches!(bridge.poll(unknown_sub), Err(BridgeError::Sub(_))));
        prop_assert!(matches!(bridge.grant_credits(unknown_sub, 1), Err(BridgeError::Sub(_))));
        prop_assert!(matches!(bridge.resnapshot(unknown_sub), Err(BridgeError::Sub(_))));
        prop_assert!(matches!(bridge.end(unknown_sub, EndReason::Cancelled), Err(BridgeError::Sub(_))));
        prop_assert!(!bridge.release(unknown_sub));
    }
}
