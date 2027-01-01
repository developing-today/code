//! Pass-4 property-based audit tests for `id_store::graph_live_sub`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use id_core::graph::live_sub::{
    DeltaOp, EndReason, GapReason, HostConfig, Row, SubEvent,
};
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{AssertionKey, GraphIndex, IndexedTriple, Pattern};
use id_store::graph_live_sub::{BridgeError, GraphLiveSubBridge, TripleTerms, decode_row_triple};
use id_store::graph_query_ir::GraphQueryIR;
use proptest::prelude::*;

static NEXT_TEST_DB: AtomicU64 = AtomicU64::new(0);

struct StaticPolicy {
    readable: bool,
    authority_gen: u64,
    disclosure: DisclosureProfile,
}

impl GraphReadPolicy for StaticPolicy {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        self.readable
    }

    fn authority_generation(&self) -> u64 {
        self.authority_gen
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        self.disclosure
    }
}

struct TempIndexPath(PathBuf);

impl TempIndexPath {
    fn new(tag: &str) -> Self {
        let id = NEXT_TEST_DB.fetch_add(1, Ordering::Relaxed);
        Self(std::env::temp_dir().join(format!(
            "id-store-audit-025850-{tag}-{}-{id}.redb",
            std::process::id()
        )))
    }
}

impl Drop for TempIndexPath {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn mk_triple(rec: u8, idx: u32, graph: [u8; 32], s: &[u8], p: &[u8], o: &[u8]) -> IndexedTriple {
    IndexedTriple {
        key: AssertionKey {
            record: [rec; 32],
            index: idx,
        },
        graph,
        subject: s.to_vec(),
        predicate: p.to_vec(),
        object: o.to_vec(),
    }
}

fn drain_events(
    bridge: &mut GraphLiveSubBridge,
    sub_id: u64,
    state: &mut BTreeSet<TripleTerms>,
) {
    // Production poll emits `reset: true` on every page of a resnapshot
    // (live_sub.rs Phase::Snapshot), so clear only on the first page.
    let mut snapshot_started = false;
    loop {
        match bridge.poll(sub_id).unwrap() {
            SubEvent::SnapshotPage {
                rows,
                complete,
                reset,
                ..
            } => {
                if reset && !snapshot_started {
                    state.clear();
                }
                snapshot_started = true;
                for row in rows {
                    state.insert(decode_row_triple(&row).unwrap());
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
                            state.insert(terms);
                        }
                        DeltaOp::Retract { key, .. } => {
                            let terms: TripleTerms = postcard::from_bytes(key).unwrap();
                            state.remove(&terms);
                        }
                        DeltaOp::Update { .. } => {}
                    }
                }
            }
            SubEvent::GapReset { .. } => {
                state.clear();
                bridge.resnapshot(sub_id).unwrap();
            }
            SubEvent::Stalled { .. } => {
                bridge.grant_credits(sub_id, 16).unwrap();
            }
            SubEvent::Heartbeat { .. }
            | SubEvent::Resumed { .. }
            | SubEvent::Terminated { .. } => break,
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn vis_key_isolation_support_refcount_and_policy_epoch_resnapshot(
        graph_byte in any::<u8>(),
        subjects in proptest::collection::vec(proptest::collection::vec(b'a'..=b'z', 1..=8), 1..=6),
        extra_obj in proptest::collection::vec(b'a'..=b'z', 1..=8),
    ) {
        let graph = [graph_byte; 32];
        let other_graph = [graph_byte.wrapping_add(1); 32];

        let mut initial = Vec::new();
        let mut expected_a = BTreeSet::new();
        for (i, subj) in subjects.iter().enumerate() {
            let idx = u32::try_from(i).unwrap();
            // Two distinct supports for each triple in target graph.
            initial.push(mk_triple(1, idx, graph, subj, b"pred", b"val"));
            initial.push(mk_triple(2, idx, graph, subj, b"pred", b"val"));
            // Distractor triple in another graph.
            initial.push(mk_triple(3, idx, other_graph, subj, b"pred", b"val"));
            expected_a.insert((graph, subj.clone(), b"pred".to_vec(), b"val".to_vec()));
        }

        let tmp = TempIndexPath::new("iso");
        let index = GraphIndex::open(&tmp.0).unwrap();
        index.rebuild(initial).unwrap();

        let policy = StaticPolicy {
            readable: true,
            authority_gen: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let query_a = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: Some(b"pred".to_vec()),
            object: None,
        });
        let query_b = GraphQueryIR::new(Pattern {
            graph: other_graph,
            subject: None,
            predicate: Some(b"none".to_vec()),
            object: None,
        });

        let mut bridge = GraphLiveSubBridge::new(HostConfig {
            store_epoch: 1,
            retention: 16,
            ring_cap: 8,
        });
        let vis_a = [0xA1u8; 32];
        let vis_b = [0xB2u8; 32];

        let sub_a = bridge
            .subscribe_pattern(&index, &policy, vis_a, &query_a, 16, None, 4)
            .unwrap();
        let sub_b = bridge
            .subscribe_pattern(&index, &policy, vis_b, &query_b, 16, None, 4)
            .unwrap();

        let mut mat_a = BTreeSet::new();
        let mut mat_b = BTreeSet::new();
        drain_events(&mut bridge, sub_a, &mut mat_a);
        drain_events(&mut bridge, sub_b, &mut mat_b);
        prop_assert_eq!(&mat_a, &expected_a);
        prop_assert!(mat_b.is_empty());

        // Reusing vis_a with a conflicting pattern fails with VisKeyPatternMismatch.
        let mismatch = bridge.subscribe_pattern(&index, &policy, vis_a, &query_b, 4, None, 4);
        prop_assert!(matches!(mismatch, Err(BridgeError::VisKeyPatternMismatch)));

        // Asserting a matching triple updates vis_a without touching vis_b.
        let added = mk_triple(9, 0, graph, b"new_s", b"pred", &extra_obj);
        let wm = bridge.apply_mutations(vis_a, &[added], &[]).unwrap();
        prop_assert!(wm.is_some());
        expected_a.insert((graph, b"new_s".to_vec(), b"pred".to_vec(), extra_obj));
        drain_events(&mut bridge, sub_a, &mut mat_a);
        drain_events(&mut bridge, sub_b, &mut mat_b);
        prop_assert_eq!(&mat_a, &expected_a);
        prop_assert!(mat_b.is_empty());

        // Withdrawing only support #1 of subject[0] keeps it materialized.
        let first_subj = &subjects[0];
        bridge
            .apply_mutations(vis_a, &[], &[mk_triple(1, 0, graph, first_subj, b"pred", b"val")])
            .unwrap();
        drain_events(&mut bridge, sub_a, &mut mat_a);
        prop_assert_eq!(&mat_a, &expected_a);

        // Policy epoch bump forces GapReset(PolicyEpoch) and resnapshot restores exact state.
        bridge.bump_policy_epoch(&vis_a);
        prop_assert!(matches!(
            bridge.poll(sub_a).unwrap(),
            SubEvent::GapReset {
                reason: GapReason::PolicyEpoch
            }
        ), "assertion failed");
        bridge.resnapshot(sub_a).unwrap();
        mat_a.clear();
        drain_events(&mut bridge, sub_a, &mut mat_a);
        prop_assert_eq!(&mat_a, &expected_a);

        // End + release lifecycle is idempotent on release.
        bridge.end(sub_a, EndReason::Cancelled).unwrap();
        prop_assert!(bridge.release(sub_a));
        prop_assert!(!bridge.release(sub_a));
    }

    #[test]
    fn unauthorized_graph_is_refused_under_disclose_unauthorized(
        graph_byte in any::<u8>(),
    ) {
        let tmp = TempIndexPath::new("unauth");
        let index = GraphIndex::open(&tmp.0).unwrap();
        let policy = StaticPolicy {
            readable: false,
            authority_gen: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let query = GraphQueryIR::new(Pattern {
            graph: [graph_byte; 32],
            subject: None,
            predicate: None,
            object: None,
        });
        let mut bridge = GraphLiveSubBridge::new(HostConfig {
            store_epoch: 1,
            retention: 8,
            ring_cap: 4,
        });
        let res = bridge.subscribe_pattern(&index, &policy, [0xCCu8; 32], &query, 4, None, 4);
        prop_assert!(matches!(res, Err(BridgeError::UnauthorizedGraph)));
    }

    #[test]
    fn decode_row_triple_rejects_short_corrupt_payloads(
        bad_key in proptest::collection::vec(any::<u8>(), 0..=16),
    ) {
        let row = Row {
            key: bad_key.clone(),
            value: bad_key,
            support: Vec::new(),
        };
        prop_assert!(matches!(decode_row_triple(&row), Err(BridgeError::CorruptRow)));
    }
}
