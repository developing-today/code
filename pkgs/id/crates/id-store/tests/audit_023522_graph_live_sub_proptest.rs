#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::graph_live_sub` (`GraphLiveSubBridge`,
//! `decode_row_triple`, `BridgeError`, and policy/pattern isolation).

use id_core::graph::live_sub::{EndReason, HostConfig, Row, SubEvent};
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{AssertionKey, GraphIndex, IndexedTriple, Pattern};
use id_store::graph_live_sub::{BridgeError, GraphLiveSubBridge, decode_row_triple};
use id_store::graph_query_ir::GraphQueryIR;
use proptest::prelude::*;
use tempfile::TempDir;

struct StaticPolicy {
    readable: bool,
    generation: u64,
    disclosure: DisclosureProfile,
}

impl GraphReadPolicy for StaticPolicy {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        self.readable
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        self.disclosure
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn decode_row_triple_round_trips_postcard_terms(
        graph in any::<[u8; 32]>(),
        subject in prop::collection::vec(any::<u8>(), 0..32),
        predicate in prop::collection::vec(any::<u8>(), 0..32),
        object in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let encoded = postcard::to_allocvec(&(graph, &subject, &predicate, &object)).unwrap();
        let row = Row {
            key: encoded.clone(),
            value: encoded,
            support: Vec::new(),
        };
        let (g, s, p, o) = decode_row_triple(&row).unwrap();
        prop_assert_eq!(g, graph);
        prop_assert_eq!(s, subject);
        prop_assert_eq!(p, predicate);
        prop_assert_eq!(o, object);
    }

    #[test]
    fn subscribe_rejects_unauthorized_disclose_and_pattern_mismatch(
        graph_a in any::<[u8; 32]>(),
        graph_b in any::<[u8; 32]>(),
        vis_bytes in any::<[u8; 32]>(),
    ) {
        prop_assume!(graph_a != graph_b);
        let dir = TempDir::new().unwrap();
        let index = GraphIndex::open(&dir.path().join("idx.redb")).unwrap();
        // A fresh index has no tables until rebuild runs (GraphIndex::open
        // docs); subscribe_pattern reads full index state, so initialize
        // the empty index first (the audit_114201 sibling pattern).
        index.rebuild(std::iter::empty()).unwrap();
        let mut bridge = GraphLiveSubBridge::new(HostConfig { store_epoch: 1, retention: 16, ring_cap: 8 });
        let vis_key = vis_bytes;

        let deny_disclose = StaticPolicy {
            readable: false,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let query_a = GraphQueryIR::new(Pattern {
            graph: graph_a,
            subject: None,
            predicate: None,
            object: None,
        });
        let err = bridge
            .subscribe_pattern(&index, &deny_disclose, vis_key, &query_a, 8, None, 16)
            .unwrap_err();
        prop_assert!(matches!(err, BridgeError::UnauthorizedGraph));

        let allow = StaticPolicy {
            readable: true,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let sub_id = bridge
            .subscribe_pattern(&index, &allow, vis_key, &query_a, 8, None, 16)
            .unwrap();

        let query_b = GraphQueryIR::new(Pattern {
            graph: graph_b,
            subject: None,
            predicate: None,
            object: None,
        });
        let mismatch = bridge
            .subscribe_pattern(&index, &allow, vis_key, &query_b, 8, None, 16)
            .unwrap_err();
        prop_assert!(matches!(mismatch, BridgeError::VisKeyPatternMismatch));

        bridge.end(sub_id, EndReason::Cancelled).unwrap();
        prop_assert!(bridge.release(sub_id));
    }

    #[test]
    fn apply_mutations_filters_non_matching_graph_and_delivers_matching_delta(
        graph in any::<[u8; 32]>(),
        other_graph in any::<[u8; 32]>(),
        vis_bytes in any::<[u8; 32]>(),
        subj in prop::collection::vec(any::<u8>(), 1..16),
        pred in prop::collection::vec(any::<u8>(), 1..16),
        obj in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        prop_assume!(graph != other_graph);
        let dir = TempDir::new().unwrap();
        let index = GraphIndex::open(&dir.path().join("idx.redb")).unwrap();
        // apply_mutations also reads full index state (delta matching
        // scans the index), so this open needs the same rebuild
        // initialization as the subscribe test above.
        index.rebuild(std::iter::empty()).unwrap();
        let mut bridge = GraphLiveSubBridge::new(HostConfig { store_epoch: 1, retention: 16, ring_cap: 8 });
        let vis_key = vis_bytes;

        let allow = StaticPolicy {
            readable: true,
            generation: 1,
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let query = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        });
        let sub_id = bridge
            .subscribe_pattern(&index, &allow, vis_key, &query, 8, None, 16)
            .unwrap();
        let _ = bridge.poll(sub_id).unwrap();

        let ignored = IndexedTriple {
            key: AssertionKey {
                record: [1u8; 32],
                index: 0,
            },
            graph: other_graph,
            subject: subj.clone(),
            predicate: pred.clone(),
            object: obj.clone(),
        };
        prop_assert_eq!(bridge.apply_mutations(vis_key, &[ignored], &[]).unwrap(), None);

        let matching = IndexedTriple {
            key: AssertionKey {
                record: [2u8; 32],
                index: 0,
            },
            graph,
            subject: subj.clone(),
            predicate: pred.clone(),
            object: obj.clone(),
        };
        let wm = bridge.apply_mutations(vis_key, &[matching], &[]).unwrap();
        prop_assert!(wm.is_some());

        let ev = bridge.poll(sub_id).unwrap();
        prop_assert!(matches!(ev, SubEvent::Delta { .. }), "expected SubEvent::Delta");
    }
}
