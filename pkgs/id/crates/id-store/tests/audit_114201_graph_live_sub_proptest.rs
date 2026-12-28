#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_store::graph_live_sub`
//! (`pkgs/id/crates/id-store/src/graph_live_sub.rs`).
//!
//! Run telemetry: model=Gemini (generic runtime), UTC=2026-12-26T11:42:01Z,
//! local=2026-12-26T05:42:01-06:00.

use std::collections::BTreeSet;

use id_core::graph::live_sub::{DeltaOp, EndReason, HostConfig, SubEvent};
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{AssertionKey, GraphIndex, IndexedTriple, Pattern};
use id_store::graph_live_sub::{BridgeError, GraphLiveSubBridge, TripleTerms, decode_row_triple};
use id_store::graph_query_ir::GraphQueryIR;
use proptest::prelude::*;
use tempfile::tempdir;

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

fn triple(
    rec: u8,
    idx: u32,
    graph: [u8; 32],
    s: Vec<u8>,
    p: Vec<u8>,
    o: Vec<u8>,
) -> IndexedTriple {
    IndexedTriple {
        key: AssertionKey {
            record: [rec; 32],
            index: idx,
        },
        graph,
        subject: s,
        predicate: p,
        object: o,
    }
}

fn drain_to_quiescent(
    bridge: &mut GraphLiveSubBridge,
    sub_id: u64,
    live: &mut BTreeSet<TripleTerms>,
) {
    for _ in 0..128 {
        match bridge.poll(sub_id).unwrap() {
            SubEvent::SnapshotPage {
                rows,
                complete,
                reset,
                ..
            } => {
                if reset {
                    live.clear();
                }
                for row in rows {
                    live.insert(decode_row_triple(&row).unwrap());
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
                            live.insert(terms);
                        }
                        DeltaOp::Retract { key, .. } => {
                            let terms: TripleTerms = postcard::from_bytes(key).unwrap();
                            live.remove(&terms);
                        }
                        DeltaOp::Update { .. } => {}
                    }
                }
            }
            SubEvent::GapReset { .. } => {
                live.clear();
                bridge.resnapshot(sub_id).unwrap();
            }
            SubEvent::Stalled { .. } => {
                bridge.grant_credits(sub_id, 32).unwrap();
            }
            SubEvent::Heartbeat { .. } | SubEvent::Resumed { .. } | SubEvent::Terminated { .. } => {
                break;
            }
        }
    }
}

fn host_cfg() -> HostConfig {
    HostConfig {
        store_epoch: 1,
        retention: 32,
        ring_cap: 16,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_unauthorized_graph_enforces_disclosure_profile(
        graph in prop::array::uniform32(any::<u8>()),
        vis_key in prop::array::uniform32(any::<u8>()),
    ) {
        let dir = tempdir().unwrap();
        let index = GraphIndex::open(dir.path().join("idx.redb")).unwrap();
        let query = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        });

        let disclose = StaticPolicy {
            readable: false,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let mut b1 = GraphLiveSubBridge::new(host_cfg());
        let err = b1
            .subscribe_pattern(&index, &disclose, vis_key, &query, 8, None, 8)
            .unwrap_err();
        prop_assert!(matches!(err, BridgeError::UnauthorizedGraph));

        let conceal = StaticPolicy {
            readable: false,
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let mut b2 = GraphLiveSubBridge::new(host_cfg());
        let sub_id = b2
            .subscribe_pattern(&index, &conceal, vis_key, &query, 8, None, 8)
            .unwrap();
        let mut live = BTreeSet::new();
        drain_to_quiescent(&mut b2, sub_id, &mut live);
        prop_assert!(live.is_empty());
    }

    #[test]
    fn prop_vis_key_pattern_mismatch_is_rejected(
        graph in prop::array::uniform32(any::<u8>()),
        vis_key in prop::array::uniform32(any::<u8>()),
        s1 in prop::collection::vec(b'a'..=b'z', 1..=8),
        s2 in prop::collection::vec(b'a'..=b'z', 1..=8),
    ) {
        prop_assume!(s1 != s2);
        let dir = tempdir().unwrap();
        let index = GraphIndex::open(dir.path().join("mismatch.redb")).unwrap();
        index.rebuild(std::iter::empty()).unwrap();
        let policy = StaticPolicy {
            readable: true,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let q1 = GraphQueryIR::new(Pattern {
            graph,
            subject: Some(s1),
            predicate: None,
            object: None,
        });
        let q2 = GraphQueryIR::new(Pattern {
            graph,
            subject: Some(s2),
            predicate: None,
            object: None,
        });
        let mut bridge = GraphLiveSubBridge::new(host_cfg());
        let _ = bridge
            .subscribe_pattern(&index, &policy, vis_key, &q1, 8, None, 8)
            .unwrap();
        let err = bridge
            .subscribe_pattern(&index, &policy, vis_key, &q2, 8, None, 8)
            .unwrap_err();
        prop_assert!(matches!(err, BridgeError::VisKeyPatternMismatch));
    }

    #[test]
    fn prop_pattern_filtering_and_multi_support_withdrawal(
        graph in prop::array::uniform32(any::<u8>()),
        vis_key in prop::array::uniform32(any::<u8>()),
        subj in prop::collection::vec(b'a'..=b'm', 1..=8),
        other_subj in prop::collection::vec(b'n'..=b'z', 1..=8),
        pred in prop::collection::vec(b'a'..=b'z', 1..=8),
        obj in prop::collection::vec(b'0'..=b'9', 1..=8),
    ) {
        let dir = tempdir().unwrap();
        let index = GraphIndex::open(dir.path().join("filter.redb")).unwrap();
        index.rebuild(std::iter::empty()).unwrap();
        let policy = StaticPolicy {
            readable: true,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let query = GraphQueryIR::new(Pattern {
            graph,
            subject: Some(subj.clone()),
            predicate: None,
            object: None,
        });
        let mut bridge = GraphLiveSubBridge::new(host_cfg());
        let sub_id = bridge
            .subscribe_pattern(&index, &policy, vis_key, &query, 32, None, 8)
            .unwrap();
        let mut live = BTreeSet::new();
        drain_to_quiescent(&mut bridge, sub_id, &mut live);
        prop_assert!(live.is_empty());

        // Non-matching mutation is filtered out and returns None.
        let non_match = triple(1, 0, graph, other_subj, pred.clone(), obj.clone());
        let wm_none = bridge.apply_mutations(vis_key, &[non_match], &[]).unwrap();
        prop_assert_eq!(wm_none, None);

        // Two distinct AssertionKeys supporting the same triple.
        let sup1 = triple(2, 0, graph, subj.clone(), pred.clone(), obj.clone());
        let sup2 = triple(3, 1, graph, subj.clone(), pred.clone(), obj.clone());
        let wm1 = bridge
            .apply_mutations(vis_key, &[sup1.clone(), sup2.clone()], &[])
            .unwrap();
        prop_assert!(wm1.is_some());
        drain_to_quiescent(&mut bridge, sub_id, &mut live);
        let expected = (graph, subj, pred, obj);
        prop_assert!(live.contains(&expected));

        // Withdrawing only one support keeps the row alive.
        let _ = bridge.apply_mutations(vis_key, &[], &[sup1]).unwrap();
        drain_to_quiescent(&mut bridge, sub_id, &mut live);
        prop_assert!(live.contains(&expected));

        // Withdrawing the final support retracts the row.
        let _ = bridge.apply_mutations(vis_key, &[], &[sup2]).unwrap();
        drain_to_quiescent(&mut bridge, sub_id, &mut live);
        prop_assert!(!live.contains(&expected));

        // End + release frees the subscription cleanly.
        bridge.end(sub_id, EndReason::Cancelled).unwrap();
        prop_assert!(bridge.release(sub_id));
        prop_assert!(!bridge.release(sub_id));
        prop_assert!(matches!(bridge.poll(sub_id), Err(BridgeError::Sub(_))));
    }
}
