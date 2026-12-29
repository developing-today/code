//! Property-based invariants for [`id_store::graph_live_sub`].
//!
//! Covers corrupt-row decoding, disclosure-profile authorization, `VisKey`
//! pattern-mismatch rejection, pattern-filtered mutation attribution, and
//! subscription lifecycle error paths.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::live_sub::{
    DeltaOp, EndReason, GapReason, HostConfig, Row, SubError, SubEvent,
};
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{AssertionKey, GraphIndex, IndexedTriple, Pattern};
use id_store::graph_live_sub::{BridgeError, GraphLiveSubBridge, TripleTerms, decode_row_triple};
use id_store::graph_query_ir::GraphQueryIR;
use proptest::prelude::*;

struct FixedPolicy {
    readable: bool,
    generation: u64,
    disclosure: DisclosureProfile,
}

impl GraphReadPolicy for FixedPolicy {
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

fn make_triple(
    rec: u8,
    idx: u32,
    graph: [u8; 32],
    subject: Vec<u8>,
    predicate: Vec<u8>,
    object: Vec<u8>,
) -> IndexedTriple {
    IndexedTriple {
        key: AssertionKey {
            record: [rec; 32],
            index: idx,
        },
        graph,
        subject,
        predicate,
        object,
    }
}

fn drain_view(bridge: &mut GraphLiveSubBridge, sub_id: u64, out: &mut BTreeSet<TripleTerms>) {
    loop {
        match bridge.poll(sub_id).unwrap() {
            SubEvent::SnapshotPage {
                rows,
                complete,
                reset,
                ..
            } => {
                if reset {
                    out.clear();
                }
                for row in rows {
                    out.insert(decode_row_triple(&row).unwrap());
                }
                if complete {
                    break;
                }
            }
            SubEvent::Delta { batch, .. } => {
                for op in &batch.ops {
                    match op {
                        DeltaOp::Insert { key, .. } => {
                            let terms: TripleTerms = postcard::from_bytes(key).unwrap();
                            out.insert(terms);
                        }
                        DeltaOp::Retract { key, .. } => {
                            let terms: TripleTerms = postcard::from_bytes(key).unwrap();
                            out.remove(&terms);
                        }
                        DeltaOp::Update { .. } => {}
                    }
                }
            }
            SubEvent::GapReset { .. } => {
                out.clear();
                bridge.resnapshot(sub_id).unwrap();
            }
            SubEvent::Stalled { .. } => {
                bridge.grant_credits(sub_id, 16).unwrap();
            }
            SubEvent::Heartbeat { .. } | SubEvent::Resumed { .. } | SubEvent::Terminated { .. } => {
                break;
            }
        }
    }
}

fn default_host_config() -> HostConfig {
    HostConfig {
        store_epoch: 1,
        retention: 16,
        ring_cap: 8,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `decode_row_triple` never panics on arbitrary byte slices and returns
    /// `BridgeError::CorruptRow` whenever `Row::key` is too short to encode a
    /// 32-byte graph ID plus three byte-slices.
    #[test]
    fn decode_row_triple_rejects_short_corrupt_payloads(
        payload in proptest::collection::vec(any::<u8>(), 0..32),
    ) {
        let row = Row {
            key: payload,
            value: Vec::new(),
            support: Vec::new(),
        };
        prop_assert!(matches!(decode_row_triple(&row), Err(BridgeError::CorruptRow)));
    }

    /// Arbitrary binary triple terms (including empty subject/predicate/object
    /// byte vectors) round-trip cleanly through `GraphLiveSubBridge` seeding
    /// and `decode_row_triple`.
    #[test]
    fn snapshot_row_terms_roundtrip_arbitrary_bytes(
        graph_seed in any::<u8>(),
        subject in proptest::collection::vec(any::<u8>(), 0..24),
        predicate in proptest::collection::vec(any::<u8>(), 0..24),
        object in proptest::collection::vec(any::<u8>(), 0..24),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let index = GraphIndex::open(&dir.path().join("idx.redb")).unwrap();
        let graph = [graph_seed; 32];
        let item = make_triple(1, 0, graph, subject.clone(), predicate.clone(), object.clone());
        index.rebuild(vec![item]).unwrap();

        let query = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        });
        let policy = FixedPolicy {
            readable: true,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let mut bridge = GraphLiveSubBridge::new(default_host_config());
        let vis_key = [graph_seed.wrapping_add(1); 32];
        let sub_id = bridge
            .subscribe_pattern(&index, &policy, vis_key, &query, 8, None, 8)
            .unwrap();

        let mut rows = BTreeSet::new();
        drain_view(&mut bridge, sub_id, &mut rows);
        prop_assert_eq!(rows.len(), 1);
        prop_assert!(rows.contains(&(graph, subject, predicate, object)));
    }

    /// Re-subscribing an already-bound `VisKey` with any differing pattern field
    /// is rejected with `BridgeError::VisKeyPatternMismatch`, whereas reusing the
    /// exact same pattern succeeds.
    #[test]
    fn vis_key_pattern_mismatch_is_rejected_and_same_pattern_succeeds(
        graph_a in any::<u8>(),
        diff_field in 0u8..4,
        subj in proptest::collection::vec(b'a'..=b'z', 1..8),
        pred in proptest::collection::vec(b'a'..=b'z', 1..8),
        obj in proptest::collection::vec(b'a'..=b'z', 1..8),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let index = GraphIndex::open(&dir.path().join("idx.redb")).unwrap();
        let policy = FixedPolicy {
            readable: true,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let base_pattern = Pattern {
            graph: [graph_a; 32],
            subject: Some(subj.clone()),
            predicate: Some(pred.clone()),
            object: Some(obj.clone()),
        };
        let mut other_pattern = base_pattern.clone();
        match diff_field {
            0 => other_pattern.graph = [graph_a.wrapping_add(1); 32],
            1 => other_pattern.subject = None,
            2 => other_pattern.predicate = None,
            _ => other_pattern.object = None,
        }

        index.rebuild(std::iter::empty()).unwrap();
        let mut bridge = GraphLiveSubBridge::new(default_host_config());
        let vis_key = [7u8; 32];
        let base_query = GraphQueryIR::new(base_pattern);
        let other_query = GraphQueryIR::new(other_pattern);

        let first = bridge.subscribe_pattern(&index, &policy, vis_key, &base_query, 4, None, 4);
        prop_assert!(first.is_ok());

        let mismatch = bridge.subscribe_pattern(&index, &policy, vis_key, &other_query, 4, None, 4);
        prop_assert!(matches!(mismatch, Err(BridgeError::VisKeyPatternMismatch)));

        let second = bridge.subscribe_pattern(&index, &policy, vis_key, &base_query, 4, None, 4);
        prop_assert!(second.is_ok());
    }

    /// `LowDisclosure` on an unreadable graph registers an empty view without
    /// leaking index triples, while `DiscloseUnauthorized` fails closed with
    /// `BridgeError::UnauthorizedGraph`.
    #[test]
    fn unauthorized_disclosure_profiles_never_leak_triples(
        graph_seed in any::<u8>(),
        low_disclosure in any::<bool>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let index = GraphIndex::open(&dir.path().join("idx.redb")).unwrap();
        let graph = [graph_seed; 32];
        index
            .rebuild(vec![make_triple(
                1,
                0,
                graph,
                b"secret".to_vec(),
                b"pred".to_vec(),
                b"val".to_vec(),
            )])
            .unwrap();

        let query = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        });
        let policy = FixedPolicy {
            readable: false,
            generation: 1,
            disclosure: if low_disclosure {
                DisclosureProfile::LowDisclosure
            } else {
                DisclosureProfile::DiscloseUnauthorized
            },
        };
        let mut bridge = GraphLiveSubBridge::new(default_host_config());
        let res = bridge.subscribe_pattern(&index, &policy, [9u8; 32], &query, 8, None, 8);
        if low_disclosure {
            let sub_id = res.unwrap();
            let mut rows = BTreeSet::new();
            drain_view(&mut bridge, sub_id, &mut rows);
            prop_assert!(rows.is_empty());
        } else {
            prop_assert!(matches!(res, Err(BridgeError::UnauthorizedGraph)));
        }
    }

    /// Mutations for unregistered `VisKey`s or triples outside a bound pattern
    /// produce `Ok(None)` and leave the view watermark unchanged; matching
    /// assertions advance the watermark and are visible after polling.
    #[test]
    fn apply_mutations_filters_non_matching_and_unregistered_views(
        graph_seed in any::<u8>(),
        target_pred in proptest::collection::vec(b'a'..=b'm', 1..8),
        other_pred in proptest::collection::vec(b'n'..=b'z', 1..8),
        subj in proptest::collection::vec(b'a'..=b'z', 1..8),
        obj in proptest::collection::vec(b'a'..=b'z', 1..8),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let index = GraphIndex::open(&dir.path().join("idx.redb")).unwrap();
        index.rebuild(std::iter::empty()).unwrap();
        let graph = [graph_seed; 32];
        let query = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: Some(target_pred.clone()),
            object: None,
        });
        let policy = FixedPolicy {
            readable: true,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let mut bridge = GraphLiveSubBridge::new(default_host_config());
        let vis_key = [11u8; 32];
        let unknown_vis = [12u8; 32];

        // Unregistered vis_key always returns Ok(None).
        let matching = make_triple(1, 0, graph, subj.clone(), target_pred.clone(), obj.clone());
        prop_assert!(bridge.apply_mutations(unknown_vis, &[matching.clone()], &[]).unwrap().is_none());

        let sub_id = bridge
            .subscribe_pattern(&index, &policy, vis_key, &query, 8, None, 8)
            .unwrap();
        let mut rows = BTreeSet::new();
        drain_view(&mut bridge, sub_id, &mut rows);
        let head_before = bridge.head(&vis_key);

        // Wrong graph and wrong predicate are filtered out.
        let wrong_graph = make_triple(
            2,
            0,
            [graph_seed.wrapping_add(1); 32],
            subj.clone(),
            target_pred.clone(),
            obj.clone(),
        );
        let wrong_pred = make_triple(3, 0, graph, subj.clone(), other_pred, obj.clone());
        prop_assert!(
            bridge
                .apply_mutations(vis_key, &[wrong_graph, wrong_pred], &[])
                .unwrap()
                .is_none()
        );
        prop_assert_eq!(bridge.head(&vis_key), head_before);

        // Matching triple advances watermark and materializes in view.
        let committed = bridge
            .apply_mutations(vis_key, &[matching.clone()], &[])
            .unwrap();
        prop_assert!(committed.is_some());
        drain_view(&mut bridge, sub_id, &mut rows);
        prop_assert!(rows.contains(&(graph, subj.clone(), target_pred.clone(), obj.clone())));

        // Policy epoch bump triggers GapReset and resnapshot preserves the live row.
        bridge.bump_policy_epoch(&vis_key);
        prop_assert!(matches!(
            bridge.poll(sub_id).unwrap(),
            SubEvent::GapReset {
                reason: GapReason::PolicyEpoch
            }
        ), "assertion failed");
        rows.clear();
        bridge.resnapshot(sub_id).unwrap();
        drain_view(&mut bridge, sub_id, &mut rows);
        prop_assert!(rows.contains(&(graph, subj, target_pred, obj)));

        // Ending and releasing transitions subsequent polls to UnknownSub.
        bridge.end(sub_id, EndReason::Cancelled).unwrap();
        prop_assert!(bridge.release(sub_id));
        prop_assert!(!bridge.release(sub_id));
        prop_assert!(matches!(
            bridge.poll(sub_id),
            Err(BridgeError::Sub(SubError::UnknownSub(_)))
        ));
    }
}
